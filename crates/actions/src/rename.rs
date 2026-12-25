//! Many new names in one step, or none of them.
use crate::{
    api::*,
    engine::Job,
    line,
    native::*,
    texts::texts,
    undo::{Step, Versions},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};
use windows::Win32::System::Com::CoCreateGuid;

struct Change {
    from: PathBuf,
    to: PathBuf,
    stamp: Stamp,
}

/// Asks something about every path on several threads. None after a cancel.
fn ask<T: Send>(
    job: &mut Job,
    paths: &[&Path],
    question: impl Fn(&Path) -> Result<T> + Sync,
) -> Option<Vec<Result<T>>> {
    let mut answers = Vec::with_capacity(paths.len());
    let threads = paths.len().div_ceil(16).min(8);
    line::run(
        line::Size {
            count: paths.len(),
            threads,
            window: threads * 32,
        },
        || (),
        |_, index, _| question(paths[index]),
        |index| Err(fail(paths[index], Reason::Other, 0)),
        |event| {
            if let line::Event::Done(_, answer) = event {
                answers.push(answer);
            }
            job.checkpoint().is_ok()
        },
    );
    (!job.cancelled).then_some(answers)
}

/// What each entry is and where it goes, or every reason why that cannot be.
fn plan(job: &mut Job, items: &[NewName]) -> std::result::Result<Vec<Change>, Vec<Failure>> {
    let mut failures = Vec::new();
    let mut changes = Vec::with_capacity(items.len());
    let mut sources = HashMap::with_capacity(items.len());
    let paths = items.iter().map(|item| &*item.path).collect::<Vec<_>>();
    let Some(stamps) = ask(job, &paths, |path| {
        safe_path(path).and_then(|_| Stamp::of(path))
    }) else {
        return Ok(Vec::new());
    };
    for (item, stamp) in items.iter().zip(stamps) {
        let path = &item.path;
        let change = || {
            safe_path(path)?;
            let parent = path
                .parent()
                .filter(|_| path.is_absolute() && path.file_name().is_some())
                .ok_or_else(|| fail(path, Reason::NameInvalid, 123))?;
            let to = named(parent, &item.name).map_err(|e| fail(path, e.reason, e.code))?;
            Ok((to, stamp?))
        };
        match change() {
            Ok((to, _)) if to == *path => {}
            Ok((to, stamp)) => {
                if sources.insert(place(path), changes.len()).is_some() {
                    failures.push(fail(path, Reason::NameInvalid, 87));
                }
                changes.push(Change {
                    from: path.clone(),
                    to,
                    stamp,
                });
            }
            Err(e) => failures.push(e),
        }
    }
    let mut targets = HashMap::<String, Vec<usize>>::with_capacity(changes.len());
    for (index, change) in changes.iter().enumerate() {
        targets.entry(place(&change.to)).or_default().push(index);
    }
    for (index, change) in changes.iter().enumerate() {
        let target = place(&change.to);
        if targets[&target].len() > 1 {
            let mut failure = fail(&changes[index].from, Reason::NameTaken, 183);
            failure.message = texts().twice.into();
            failures.push(failure);
        } else if !sources.contains_key(&target) {
            match entry(&change.to) {
                Ok(None) => {}
                Ok(Some(_)) => failures.push(fail(&change.from, Reason::NameTaken, 183)),
                Err(e) => failures.push(fail(&change.from, e.reason, e.code)),
            }
        }
    }
    if failures.is_empty() {
        Ok(changes)
    } else {
        Err(failures)
    }
}

/// Everything that is held by someone. Waits a moment for programs that are about to let go.
fn held(job: &mut Job, changes: &[Change]) -> Vec<Failure> {
    let mut delays = [30, 70, 140, 260, 500].into_iter();
    let mut waiting = changes.iter().collect::<Vec<_>>();
    loop {
        let mut failures = Vec::new();
        let paths = waiting.iter().map(|c| &*c.from).collect::<Vec<_>>();
        let Some(answers) = ask(job, &paths, deletable) else {
            return failures;
        };
        let mut answers = answers.into_iter();
        waiting.retain(|_| match answers.next().unwrap_or(Ok(())) {
            Ok(()) => false,
            Err(e) => {
                let locked = matches!(e.code, 5 | 32 | 33);
                failures.push(if locked {
                    fail(&e.path, Reason::InUse, e.code)
                } else {
                    e
                });
                true
            }
        });
        let passing = failures.iter().all(|e| e.reason == Reason::InUse);
        let delay = delays.next().filter(|_| !failures.is_empty() && passing);
        match delay {
            Some(delay) if job.checkpoint().is_ok() => {
                std::thread::sleep(Duration::from_millis(delay));
            }
            _ => return failures,
        }
    }
}

/// The entries in the order that finds every name free. The last of a chain goes first. In a ring, one
/// steps aside for the others, and it is the first entry of its group.
fn groups(changes: &[Change]) -> Vec<(Vec<usize>, bool)> {
    let holders = changes
        .iter()
        .enumerate()
        .map(|(index, change)| (place(&change.from), index))
        .collect::<HashMap<_, _>>();
    let follows = changes
        .iter()
        .map(|change| holders.get(&place(&change.to)).copied())
        .collect::<Vec<_>>();
    // Contents get their names before the folder around them changes its own.
    let mut order = (0..changes.len()).collect::<Vec<_>>();
    order.sort_by_key(|&index| std::cmp::Reverse(changes[index].from.components().count()));
    let mut seen = vec![false; changes.len()];
    let mut groups = Vec::new();
    for start in order {
        if std::mem::replace(&mut seen[start], true) {
            continue;
        }
        let mut chain = vec![start];
        let mut last = start;
        let mut ring = false;
        while let Some(next) = follows[last].filter(|&next| next != last) {
            ring = next == start;
            if std::mem::replace(&mut seen[next], true) {
                break;
            }
            chain.push(next);
            last = next;
        }
        groups.push((chain, ring));
    }
    groups
}

fn hop(job: &mut Job, from: &Path, to: &Path, stamp: Stamp) -> Result<()> {
    if let Some((_, after)) = carry(from, to, |_| true) {
        let step = Step::carried(to.to_owned(), from.to_owned(), stamp, after);
        job.steps.push(step);
        return Ok(());
    }
    rename(from, to, false).map_err(|e| fail(from, e.reason, e.code))?;
    job.steps
        .push(Step::moved(to.to_owned(), from.to_owned(), stamp));
    Ok(())
}

fn apply(job: &mut Job, changes: &[Change]) -> Result<()> {
    for (group, ring) in groups(changes) {
        let first = &changes[group[0]];
        let mut aside = None;
        if ring {
            job.checkpoint()?;
            job.status.current = Some(first.from.clone());
            let guid = unsafe { CoCreateGuid() }.map_err(|e| win_error(&first.from, e))?;
            let path = first.from.with_file_name(format!(".trellis-{guid:?}.tmp"));
            hop(job, &first.from, &path, first.stamp)?;
            aside = Some(path);
        }
        for &index in group.iter().rev() {
            let change = &changes[index];
            job.status.current = Some(change.from.clone());
            job.checkpoint()?;
            match aside.take_if(|_| index == group[0]) {
                Some(path) => {
                    let stamp = Stamp::of(&path)?;
                    hop(job, &path, &change.to, stamp)
                        .map_err(|e| fail(&change.from, e.reason, e.code))?;
                }
                None => hop(job, &change.from, &change.to, change.stamp)?,
            }
            job.status.items_done += 1;
        }
    }
    Ok(())
}

/// Gives back the earlier names. What refuses keeps its step, so that undo can try again.
fn roll_back(job: &mut Job) {
    let mut versions = Versions::new();
    let mut left = Vec::new();
    while let Some(step) = job.steps.pop() {
        match step.apply(None, &mut versions) {
            Ok(_) => job.status.items_done = job.status.items_done.saturating_sub(1),
            Err(mut e) => {
                e.message = (texts().not_back)(&e.message);
                job.status.failures.push(e);
                left.push(step);
            }
        }
    }
    left.reverse();
    job.steps = left;
    job.refresh(&versions);
}

pub(crate) fn execute(job: &mut Job, items: Vec<NewName>) {
    job.status.items_total = items.len() as u64;
    let changes = match plan(job, &items) {
        Ok(changes) => changes,
        Err(failures) => {
            job.status.failures = failures;
            return;
        }
    };
    if job.cancelled {
        return;
    }
    job.status.state = ActionState::Running;
    for change in &changes {
        job.make_way(&change.from);
    }
    let failures = held(job, &changes);
    if job.cancelled || !failures.is_empty() {
        failures.into_iter().for_each(|e| job.error(e));
        return;
    }
    job.status.items_done = (items.len() - changes.len()) as u64;
    if let Err(e) = apply(job, &changes) {
        job.error(e);
        roll_back(job);
    }
    let steps = job.steps.iter().filter_map(Step::arrival);
    let back = steps.map(|step| Arrival {
        from: step.to,
        to: step.from,
        whole: true,
    });
    let arrivals = settle(back.collect());
    let mut ends = arrivals
        .iter()
        .map(|a| (a.from.as_path(), a))
        .collect::<HashMap<_, _>>();
    // In the order they were asked for.
    let mut sorted = items
        .iter()
        .filter_map(|item| ends.remove(item.path.as_path()).cloned())
        .collect::<Vec<_>>();
    sorted.extend(ends.into_values().cloned());
    job.status.results = sorted.iter().map(|a| a.to.clone()).collect();
    job.arrive(sorted);
}

/// Joins moves that followed each other, so that each entry goes from its first place to its last one.
pub(crate) fn settle(moves: Vec<Arrival>) -> Vec<Arrival> {
    let mut ends = Vec::<Arrival>::with_capacity(moves.len());
    let mut known = HashMap::<PathBuf, usize>::with_capacity(moves.len());
    let around = |path: &Path, known: &HashMap<PathBuf, usize>| {
        let mut folders = path.ancestors().skip(1);
        folders.find_map(|folder| known.get(folder).map(|&i| (i, folder.to_owned())))
    };
    // Looking through everything for the contents of a folder is only worth it when there are some.
    let places = moves
        .iter()
        .map(|step| (step.from.clone(), 0))
        .collect::<HashMap<_, _>>();
    let nested = moves
        .iter()
        .any(|step| around(&step.from, &places).is_some());
    for step in moves {
        if nested {
            for (index, end) in ends.iter_mut().enumerate() {
                if let Ok(rest) = end.to.strip_prefix(&step.from)
                    && !rest.as_os_str().is_empty()
                {
                    known.remove(&end.to);
                    end.to = step.to.join(rest);
                    known.insert(end.to.clone(), index);
                }
            }
        }
        let index = match known.remove(&step.from) {
            Some(index) => {
                ends[index].to = step.to;
                index
            }
            None => {
                // It may have moved along with its folder before.
                let from = match around(&step.from, &known) {
                    Some((index, folder)) => {
                        let rest = step.from.strip_prefix(&folder).unwrap_or(&step.from);
                        ends[index].from.join(rest)
                    }
                    None => step.from,
                };
                ends.push(Arrival {
                    from,
                    to: step.to,
                    whole: step.whole,
                });
                ends.len() - 1
            }
        };
        known.insert(ends[index].to.clone(), index);
    }
    ends
}
