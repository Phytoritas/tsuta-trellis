use crate::{api::*, native::*, recycle, transfer};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

pub(crate) struct Record {
    pub id: ActionId,
    pub kind: ActionKind,
    pub steps: Vec<Step>,
}

pub(crate) type Versions = HashMap<PathBuf, (Stamp, Stamp)>;
#[derive(Default)]
pub(crate) struct History {
    records: VecDeque<Record>,
    reserved: Option<Record>,
    busy: bool,
}
impl History {
    pub fn reserve(&mut self, id: ActionId) -> bool {
        if self.busy || self.records.back().is_none_or(|record| record.id != id) {
            return false;
        }
        self.reserved = self.records.pop_back();
        self.busy = true;
        true
    }
    pub fn reserved_id(&self) -> Option<ActionId> {
        self.reserved.as_ref().map(|record| record.id)
    }
    pub fn take_reserved(&mut self) -> Option<Record> {
        self.reserved.take()
    }
    pub fn release(&mut self) {
        if let Some(record) = self.reserved.take() {
            self.records.push_back(record)
        }
        self.busy = false;
    }
    pub fn push(&mut self, id: ActionId, kind: ActionKind, steps: Vec<Step>) {
        self.records.push_back(Record { id, kind, steps });
        if self.records.len() > 64 {
            self.records.pop_front();
        }
    }
    // Only advance a copy's version through a verified, unedited round trip.
    pub fn refresh(&mut self, versions: &Versions) {
        if versions.is_empty() {
            return;
        }
        for record in &mut self.records {
            refresh_steps(&mut record.steps, versions);
        }
    }
    pub fn available(&self) -> Option<(ActionId, ActionKind)> {
        if self.busy {
            None
        } else {
            self.records.back().map(|r| (r.id, r.kind))
        }
    }
}

pub(crate) fn refresh_steps(steps: &mut [Step], versions: &Versions) {
    for step in steps {
        let (path, stamp, folder) = match step {
            Step::Copy(path, stamp) | Step::Move { path, stamp, .. } => (path, stamp, false),
            Step::Empty(path, stamp)
            | Step::Recreate {
                template: Some((path, stamp)),
                ..
            } => (path, stamp, true),
            _ => continue,
        };
        if let Some((before, after)) = versions.get(path)
            && (*before == *stamp || (folder && before.same_item(stamp)))
        {
            *stamp = *after;
        }
    }
}

pub(crate) enum Step {
    Copy(PathBuf, Stamp),
    Empty(PathBuf, Stamp),
    Move {
        path: PathBuf,
        original: PathBuf,
        stamp: Stamp,
        previous: Option<Stamp>,
    },
    Recreate {
        path: PathBuf,
        template: Option<(PathBuf, Stamp)>,
        identity: Arc<OnceLock<Stamp>>,
    },
    DirectoryTimes {
        from: PathBuf,
        path: PathBuf,
        meta: fs::Metadata,
        previous: Stamp,
        identity: Arc<OnceLock<Stamp>>,
    },
    Restore(PathBuf, recycle::Ticket),
}
pub(crate) use crate::recycle::trash;
impl Step {
    pub fn arrival(&self) -> Option<Arrival> {
        let (from, to, whole) = match self {
            Self::Move { path, original, .. } => (path, original, true),
            Self::DirectoryTimes { from, path, .. } => (from, path, false),
            _ => return None,
        };
        Some(Arrival {
            from: from.clone(),
            to: to.clone(),
            whole,
        })
    }
    pub fn moved(path: PathBuf, original: PathBuf, before: Stamp) -> Self {
        let after = before.after_rename(&path).ok();
        Self::Move {
            path,
            original,
            stamp: after.unwrap_or(before),
            previous: after.filter(|s| s.same_data(&before)).map(|_| before),
        }
    }
    pub fn mutates_existing(&self) -> bool {
        matches!(self, Self::Copy(..) | Self::Move { .. } | Self::Empty(..))
    }
    pub fn path(&self) -> &Path {
        match self {
            Self::Copy(p, _)
            | Self::Empty(p, _)
            | Self::Move { path: p, .. }
            | Self::Recreate { path: p, .. }
            | Self::DirectoryTimes { path: p, .. }
            | Self::Restore(p, _) => p,
        }
    }
    pub fn apply(
        &self,
        journal: Option<Arc<crate::journal::Journal>>,
        versions: &mut Versions,
    ) -> Result<Option<PathBuf>> {
        let path = self.path();
        match self {
            Self::Copy(_, stamp) => {
                stamp.check(path, true)?;
                let ticket = trash(path, stamp)?;
                #[cfg(test)]
                crate::tests::observe_undo(path, &ticket);
                drop(ticket);
                Ok(None)
            }
            Self::Empty(_, stamp) => {
                retry_lock(|| {
                    let current = Stamp::of(path)?;
                    if !current.same_item(stamp) {
                        return Err(fail(path, Reason::InUse, 1006));
                    }
                    remove_verified(path, &current)
                })?;
                Ok(None)
            }
            Self::Move {
                original,
                stamp,
                previous,
                ..
            } => {
                let before = Stamp::of(path)?;
                if !before.same_item(stamp) {
                    return Err(fail(path, Reason::InUse, 1006));
                }
                let current = match rename(path, original, false) {
                    Err(e) if e.code == 17 => {
                        let after = transfer::cross_back(path, original, before, journal)?;
                        (before == *stamp).then_some(after)
                    }
                    other => {
                        other?;
                        before
                            .after_rename(original)
                            .ok()
                            .filter(|now| before == *stamp && now.same_data(stamp))
                    }
                };
                if let (Some(previous), Some(current)) = (previous, current) {
                    versions.insert(original.clone(), (*previous, current));
                }
                Ok(Some(original.clone()))
            }
            Self::Recreate {
                template, identity, ..
            } => {
                if let Some((from, stamp)) = template {
                    stamp.check(from, false)?;
                    directory(from, path)?;
                } else {
                    fs::create_dir(path).map_err(|e| io_error(path, e))?;
                }
                let _ = identity.set(Stamp::of(path)?);
                Ok(Some(path.to_owned()))
            }
            Self::DirectoryTimes {
                meta,
                identity,
                previous,
                ..
            } => {
                let current = identity
                    .get()
                    .ok_or_else(|| fail(path, Reason::InUse, 32))?
                    .set_folder_meta(path, meta)?;
                versions.insert(path.to_owned(), (*previous, current));
                Ok(None)
            }
            Self::Restore(_, ticket) => {
                if entry(path)?.is_some() {
                    return Err(fail(path, Reason::NameTaken, 183));
                }
                recycle::restore(path, ticket)?;
                Ok(Some(path.to_owned()))
            }
        }
    }
}
