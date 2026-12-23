use crate::{api::*, data};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};
use windows::{
    Win32::{
        Foundation::*,
        System::{Com::*, Ole::*, SystemServices::*},
        UI::{
            Shell::*,
            WindowsAndMessaging::{IDC_ARROW, LoadCursorW, PostMessageW, SetCursor, WM_USER},
        },
    },
    core::*,
};

thread_local! {
    /// What a window of this thread carries at the moment.
    static CARRIED: RefCell<Option<IDataObject>> = const { RefCell::new(None) };
}

/// Returns when the files were let go. SHDoDragDrop would do all of this, but after its first use in a process
/// Windows hides the label of files that come from other programs.
pub(crate) fn start(hwnd: HWND, object: &IDataObject) -> Result<DropEffect> {
    // Files can be carried without an image too.
    let _ = attach_image(hwnd, object);
    let previous = CARRIED.replace(Some(object.clone()));
    let allowed = DROPEFFECT_COPY | DROPEFFECT_MOVE;
    let mut effect = DROPEFFECT_NONE;
    let outcome = unsafe { DoDragDrop(object, &IDropSource::from(Source), allowed, &mut effect) };
    CARRIED.replace(previous);
    outcome.ok()?;
    Ok(match effect {
        DROPEFFECT_MOVE => DropEffect::Move,
        DROPEFFECT_COPY => DropEffect::Copy,
        _ => DropEffect::None,
    })
}

/// The image beside the mouse, as Windows draws it for these files, with room for a label.
fn attach_image(hwnd: HWND, object: &IDataObject) -> Result<()> {
    unsafe {
        let helper: IDragSourceHelper2 =
            CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER)?;
        helper.SetFlags(DSH_ALLOWDROPDESCRIPTIONTEXT.0 as u32)?;
        helper.InitializeFromWindow(Some(hwnd), None, object)
    }
}

#[implement(IDropSource)]
struct Source;

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() || keys.contains(MK_RBUTTON) {
            DRAGDROP_S_CANCEL
        } else if keys.contains(MK_LBUTTON) {
            S_OK
        } else {
            DRAGDROP_S_DROP
        }
    }

    /// The window with the image also draws the label, so it is told about every change.
    fn GiveFeedback(&self, effect: DROPEFFECT) -> HRESULT {
        const SHOW_SIGN: u32 = WM_USER + 2;
        const DRAW_AGAIN: u32 = WM_USER + 3;
        let object = CARRIED.with_borrow(Clone::clone);
        let number = |name| data::number(object.as_ref()?, name);
        let shown = number(w!("IsShowingLayered")).is_some_and(|shown| shown != 0);
        let Some(window) = number(w!("DragWindow")).filter(|_| shown) else {
            return DRAGDROP_S_USEDEFAULTCURSORS;
        };
        let described =
            number(CFSTR_DROPDESCRIPTION).is_some_and(|image| image != DROPIMAGE_INVALID.0 as u32);
        let sign = match effect {
            _ if described => 0,
            _ if effect.contains(DROPEFFECT_COPY) => 3,
            _ if effect.contains(DROPEFFECT_MOVE) => 2,
            _ if effect.contains(DROPEFFECT_LINK) => 4,
            _ => 1,
        };
        let window = Some(HWND(window as i32 as isize as _));
        unsafe {
            SetCursor(LoadCursorW(None, IDC_ARROW).ok());
            let _ = PostMessageW(window, SHOW_SIGN, WPARAM(sign), LPARAM(0));
            let _ = PostMessageW(window, DRAW_AGAIN, WPARAM(0), LPARAM(0));
        }
        S_OK
    }
}

thread_local! {static TARGETS:RefCell<HashMap<u64,Rc<State>>>=RefCell::default();}
static NEXT: AtomicU64 = AtomicU64::new(1);
pub(crate) fn release(id: u64) {
    let _removed = TARGETS.with_borrow_mut(|map| map.remove(&id));
}

pub(crate) fn register(hwnd: HWND, handler: Rc<dyn DropHandler>) -> Result<(u64, IDropTarget)> {
    let state = Rc::new(State {
        hwnd,
        handler,
        helper: unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }.ok(),
        active: Cell::new(None),
        busy: Cell::new(false),
    });
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let target: IDropTarget = Target { id }.into();
    unsafe { RegisterDragDrop(hwnd, &target)? }
    TARGETS.with_borrow_mut(|map| map.insert(id, state));
    Ok((id, target))
}

#[implement(IDropTarget)]
struct Target {
    id: u64,
}
struct State {
    hwnd: HWND,
    helper: Option<IDropTargetHelper>,
    handler: Rc<dyn DropHandler>,
    active: Cell<Option<Held>>,
    busy: Cell<bool>,
}

/// Files over the window, and what the label beside the mouse says about them.
struct Held {
    drag: Drag,
    object: IDataObject,
    label: Option<(DropEffect, &'static str, String)>,
}

impl Held {
    /// Some programs show no label for their files, so a failure means nothing.
    fn tell(&mut self, effect: DropEffect, words: Option<(&'static str, String)>) {
        let image = match effect {
            DropEffect::Copy => DROPIMAGE_COPY,
            DropEffect::Move => DROPIMAGE_MOVE,
            DropEffect::None => DROPIMAGE_INVALID,
        };
        let label = words
            .filter(|_| effect != DropEffect::None)
            .map(|(words, name)| (effect, words, name));
        if label != self.label {
            let _ = match &label {
                Some((_, words, name)) => data::set_label(&self.object, image, words, name),
                None => data::set_label(&self.object, DROPIMAGE_INVALID, "", ""),
            };
            self.label = label;
        }
    }
}

impl State {
    // An extension or the handler can run a nested message loop. Never hold
    // a borrow across COM or screen calls, and decline nested drops.
    fn visit(
        &self,
        out: *mut DROPEFFECT,
        callback: impl FnOnce(DROPEFFECT) -> DROPEFFECT,
    ) -> Result<()> {
        if out.is_null() {
            return Err(E_POINTER.into());
        }
        let allowed = unsafe { out.replace(DROPEFFECT_NONE) };
        if self.busy.replace(true) {
            return Ok(());
        }
        let result = catch_unwind(AssertUnwindSafe(|| callback(allowed)));
        self.busy.set(false);
        unsafe { out.write(result.map_err(|_| E_FAIL)?) }
        Ok(())
    }

    fn update(
        &self,
        data: Option<&IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        allowed: DROPEFFECT,
        dropping: bool,
    ) -> DROPEFFECT {
        let Some(mut held) = self.active.take() else {
            return DROPEFFECT_NONE;
        };
        let drag = &mut held.drag;
        drag.x = pt.x;
        drag.y = pt.y;
        drag.control = keys.contains(MK_CONTROL);
        drag.shift = keys.contains(MK_SHIFT);
        drag.can_copy = allowed.contains(DROPEFFECT_COPY);
        drag.can_move = allowed.contains(DROPEFFECT_MOVE);
        let point = POINT { x: pt.x, y: pt.y };
        let (choice, effect) = match self.handler.over(drag) {
            DropEffect::Copy if drag.can_copy => (DropEffect::Copy, DROPEFFECT_COPY),
            DropEffect::Move if drag.can_move => (DropEffect::Move, DROPEFFECT_MOVE),
            _ => (DropEffect::None, DROPEFFECT_NONE),
        };
        let words = if dropping { None } else { self.handler.words() };
        held.tell(choice, words);
        if let Some(helper) = &self.helper {
            let _ = unsafe {
                match data {
                    Some(obj) if dropping => helper.Drop(obj, &point, effect),
                    Some(obj) => helper.DragEnter(self.hwnd, obj, &point, effect),
                    None => helper.DragOver(&point, effect),
                }
            };
        }
        if dropping {
            if choice != DropEffect::None {
                self.handler.dropped(&held.drag, choice)
            }
            self.handler.leave();
            // The engine owns source deletion after verified copies. A MOVE
            // result to another application could make it delete immediately.
            if choice == DropEffect::Move && !held.drag.own {
                return DROPEFFECT_NONE;
            }
        } else {
            self.active.set(Some(held))
        }
        effect
    }
}

impl Target {
    fn state(&self) -> Result<Rc<State>> {
        TARGETS
            .with_borrow(|map| map.get(&self.id).cloned())
            .ok_or_else(|| E_FAIL.into())
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        obj: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        out: *mut DROPEFFECT,
    ) -> Result<()> {
        let state = self.state()?;
        state.visit(out, |allowed| {
            state.active.set(None);
            let Some(obj) = obj.as_ref() else {
                return DROPEFFECT_NONE;
            };
            let Some(files) = data::files(obj) else {
                return DROPEFFECT_NONE;
            };
            state.active.set(Some(Held {
                drag: Drag {
                    paths: files.paths,
                    x: 0,
                    y: 0,
                    control: false,
                    shift: false,
                    can_copy: false,
                    can_move: false,
                    own: CARRIED.with_borrow(Option::is_some),
                },
                object: obj.clone(),
                label: None,
            }));
            state.update(Some(obj), keys, pt, allowed, false)
        })
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        let state = self.state()?;
        state.visit(out, |allowed| state.update(None, keys, pt, allowed, false))
    }
    fn DragLeave(&self) -> Result<()> {
        let state = self.state()?;
        state.visit(&mut DROPEFFECT::default(), |_| {
            if let Some(mut held) = state.active.take() {
                held.tell(DropEffect::None, None);
            }
            if let Some(helper) = &state.helper {
                let _ = unsafe { helper.DragLeave() };
            }
            state.handler.leave();
            DROPEFFECT_NONE
        })
    }
    fn Drop(
        &self,
        obj: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        out: *mut DROPEFFECT,
    ) -> Result<()> {
        let state = self.state()?;
        state.visit(out, |allowed| {
            state.update(obj.as_ref(), keys, pt, allowed, true)
        })
    }
}

#[test]
fn nested_drag_does_not_consume_the_outer_drop() {
    use crate::{shell, tests::Temp};
    let _apt = shell::Apartment::enter().unwrap();
    let root = Temp::new();
    let file = root.0.join("item");
    std::fs::write(&file, b"contents").unwrap();
    let object = crate::selection::object(&[Item {
        path: file,
        folder: false,
    }])
    .unwrap();
    struct Handler {
        target: IDropTarget,
        count: Cell<u32>,
    }
    impl DropHandler for Handler {
        fn over(&self, _: &Drag) -> DropEffect {
            let mut nested = DROPEFFECT_COPY;
            unsafe {
                self.target
                    .DragOver(MK_CONTROL, POINTL::default(), &mut nested)
            }
            .unwrap();
            assert_eq!(nested, DROPEFFECT_NONE);
            DropEffect::Copy
        }
        fn dropped(&self, drag: &Drag, effect: DropEffect) {
            assert!(drag.control);
            assert_eq!(effect, DropEffect::Copy);
            self.count.set(self.count.get() + 1);
        }
        fn leave(&self) {}
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let target: IDropTarget = Target { id }.into();
    let handler = Rc::new(Handler {
        target: target.clone(),
        count: Cell::new(0),
    });
    let state = Rc::new(State {
        hwnd: HWND::default(),
        handler: handler.clone(),
        helper: None,
        active: Cell::new(None),
        busy: Cell::new(false),
    });
    TARGETS.with_borrow_mut(|map| map.insert(id, state));
    let mut effect = DROPEFFECT_COPY;
    unsafe {
        target
            .DragEnter(&object, MK_CONTROL, POINTL::default(), &mut effect)
            .unwrap();
        assert_eq!(effect, DROPEFFECT_COPY);
        target
            .Drop(&object, MK_CONTROL, POINTL::default(), &mut effect)
            .unwrap();
    }
    assert_eq!(handler.count.get(), 1);
    release(id);
}

#[test]
fn the_label_beside_the_mouse_follows_the_answers() {
    use crate::{shell, tests::Temp};
    let _apt = shell::Apartment::enter().unwrap();
    let root = Temp::new();
    let file = root.0.join("item");
    std::fs::write(&file, b"contents").unwrap();
    let object = crate::selection::object(&[Item {
        path: file,
        folder: false,
    }])
    .unwrap();
    struct Handler;
    impl DropHandler for Handler {
        fn over(&self, drag: &Drag) -> DropEffect {
            match (drag.x, drag.control) {
                (0, _) => DropEffect::None,
                (_, true) => DropEffect::Copy,
                _ => DropEffect::Move,
            }
        }
        fn words(&self) -> Option<(&'static str, String)> {
            Some(("to %1", "folder".repeat(60)))
        }
        fn dropped(&self, _: &Drag, _: DropEffect) {}
        fn leave(&self) {}
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let target: IDropTarget = Target { id }.into();
    let state = Rc::new(State {
        hwnd: HWND::default(),
        handler: Rc::new(Handler),
        helper: None,
        active: Cell::new(None),
        busy: Cell::new(false),
    });
    TARGETS.with_borrow_mut(|map| map.insert(id, state));
    let (here, both) = (POINTL { x: 1, y: 0 }, DROPEFFECT_COPY | DROPEFFECT_MOVE);
    let mut name = "folder".repeat(60);
    name.truncate(259);
    unsafe {
        let none = MODIFIERKEYS_FLAGS::default();
        target
            .DragEnter(&object, none, here, &mut both.clone())
            .unwrap();
        let moves = (DROPIMAGE_MOVE, "to %1".to_owned(), name.clone());
        assert_eq!(data::label(&object), moves);
        let image = data::number(&object, CFSTR_DROPDESCRIPTION);
        assert_eq!(image, Some(DROPIMAGE_MOVE.0 as u32));
        target
            .DragOver(MK_CONTROL, here, &mut both.clone())
            .unwrap();
        let copies = (DROPIMAGE_COPY, "to %1".to_owned(), name);
        assert_eq!(data::label(&object), copies);
        let nothing = (DROPIMAGE_INVALID, String::new(), String::new());
        target
            .DragOver(none, POINTL::default(), &mut both.clone())
            .unwrap();
        assert_eq!(data::label(&object), nothing);
        target.DragOver(none, here, &mut both.clone()).unwrap();
        assert_eq!(data::label(&object), moves);
        target.DragLeave().unwrap();
        assert_eq!(data::label(&object), nothing);
    }
    release(id);
}
