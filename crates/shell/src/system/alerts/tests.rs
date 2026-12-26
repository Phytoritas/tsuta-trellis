use super::*;
use std::cell::RefCell;
use windows::Win32::Foundation::E_FAIL;

#[test]
fn only_undecided_permission_can_still_be_requested() {
    assert_eq!(
        permission(Ok(Access::Unspecified)),
        Err(Problem::Unspecified)
    );
    assert_eq!(permission(Ok(Access::Allowed)), Ok(()));
    assert_eq!(permission(Ok(Access::Denied)), Err(Problem::Access));
    assert_eq!(permission(Err(E_FAIL.into())), Err(Problem::Access));
}

struct Fake {
    calls: RefCell<Vec<Wish>>,
    fail: Option<Wish>,
}

impl Fake {
    fn record(&self, action: Wish) -> Result<()> {
        self.calls.borrow_mut().push(action);
        if self.fail == Some(action) {
            Err(E_FAIL.into())
        } else {
            Ok(())
        }
    }
}
impl Source for Fake {
    fn list(&self) -> Result<Vec<Alert>> {
        self.record(Wish::Read)?;
        Ok(Vec::new())
    }
    fn launch(&self, key: Key, window: Option<WindowId>) -> Result<()> {
        self.record(Wish::Open(key, window))
    }
    fn remove(&self, key: Key) -> Result<()> {
        self.record(Wish::Remove(key))
    }
    fn clear(&self) -> Result<()> {
        self.record(Wish::Clear)
    }
}

#[test]
fn only_a_successful_open_dismisses_and_neither_action_enumerates() {
    let key = Key { id: 1, stamp: 2 };
    let open = Wish::Open(key, Some(WindowId(3)));
    let mut fake = Fake {
        calls: RefCell::default(),
        fail: Some(open),
    };
    assert_eq!(apply(&fake, open).unwrap_err(), Problem::Open);
    assert_eq!(fake.calls.take(), [open]);
    fake.fail = None;
    apply(&fake, open).unwrap();
    assert_eq!(fake.calls.take(), [open, Wish::Remove(key)]);
    fake.fail = Some(Wish::Clear);
    assert_eq!(apply(&fake, Wish::Clear).unwrap_err(), Problem::Clear);
    assert_eq!(fake.calls.take(), [Wish::Clear]);
    fake.fail = None;
    apply(&fake, Wish::Clear).unwrap();
    assert_eq!(fake.calls.take(), [Wish::Clear]);
}

#[test]
fn mixed_arrivals_group_by_id_and_windows_ticks_become_unix_seconds() {
    let row = |id, app: &str| Alert {
        key: Key {
            id,
            stamp: (11_644_473_600 + i64::from(id)) * 10_000_000,
        },
        app: app.into(),
        name: "Private".into(),
        title: "Mock title".into(),
        body: "Mock body".into(),
    };
    let rows = grouped(vec![row(2, "a"), row(3, "b"), row(1, "b"), row(4, "a")]);
    assert_eq!(
        rows.iter().map(Alert::seconds).collect::<Vec<_>>(),
        [4, 2, 3, 1]
    );
    let debug = format!(
        "{:?}",
        Event::Alerts(Change::Answer(1, Wish::Read, Ok(rows)))
    );
    assert!(!debug.contains("Private") && !debug.contains("Mock"))
}
