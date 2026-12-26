//! A copy-only OLE exchange. The source is queried and decoded on a worker.
use super::{Content, Destination, Found, MOST_PICTURE, MOST_TEXT, formats, open::Formats};
use crate::pump::lock;
use std::{
    cell::Cell,
    io::Write,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
use windows::{
    Win32::{
        Foundation::*,
        Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
        System::{
            Com::*,
            DataExchange::RegisterClipboardFormatW,
            Memory::*,
            Ole::*,
            SystemServices::*,
            Threading::{GetCurrentThreadId, SetEvent, WaitForSingleObject},
        },
        UI::{
            Input::KeyboardAndMouse::*,
            Shell::{
                CFSTR_FILECONTENTS, CFSTR_FILEDESCRIPTORW, CFSTR_INETURLW, FD_ATTRIBUTES,
                FD_FILESIZE, FD_UNICODE, FILEDESCRIPTORW, FILEGROUPDESCRIPTORW, SHCreateMemStream,
                SHCreateStdEnumFmtEtc,
            },
            WindowsAndMessaging::*,
        },
    },
    core::*,
};

pub struct Apartment(std::marker::PhantomData<*mut ()>);
impl Apartment {
    pub fn enter() -> Result<Self> {
        unsafe { OleInitialize(None)? };
        Ok(Self(std::marker::PhantomData))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { OleUninitialize() }
    }
}

pub struct Registration(HWND);
impl Drop for Registration {
    fn drop(&mut self) {
        let _ = unsafe { RevokeDragDrop(self.0) };
    }
}

type Receive = Arc<dyn Fn(String, Option<(Content, String)>) + Send + Sync>;
type Hit = Box<dyn Fn(POINTL) -> Option<String> + Send + Sync>;
#[implement(IDropTarget)]
struct Target {
    /// Only bar buttons need a hit test. The drawer takes the whole surface.
    hit: Option<Hit>,
    over: Box<dyn Fn(Option<String>) + Send + Sync>,
    pointed: Mutex<Option<String>>,
    receive: Receive,
    origin: Mutex<Destination>,
}

pub fn register(
    window: HWND,
    over: impl Fn(bool) + Send + Sync + 'static,
    receive: impl Fn(Option<(Content, String)>) + Send + Sync + 'static,
) -> Result<Registration> {
    register_target(
        window,
        None,
        move |key| over(key.is_some()),
        move |_, item| receive(item),
    )
}

/// Hit-test at release, before reading data. The bar may rearrange its
/// buttons while a drag source prepares a file on a worker.
pub fn register_at(
    window: HWND,
    hit: impl Fn(POINTL) -> Option<String> + Send + Sync + 'static,
    over: impl Fn(Option<String>) + Send + Sync + 'static,
    receive: impl Fn(String, Option<(Content, String)>) + Send + Sync + 'static,
) -> Result<Registration> {
    register_target(window, Some(Box::new(hit)), over, receive)
}

fn register_target(
    window: HWND,
    hit: Option<Hit>,
    over: impl Fn(Option<String>) + Send + Sync + 'static,
    receive: impl Fn(String, Option<(Content, String)>) + Send + Sync + 'static,
) -> Result<Registration> {
    let target: IDropTarget = Target {
        hit,
        over: Box::new(over),
        pointed: Mutex::default(),
        receive: Arc::new(receive),
        origin: Mutex::default(),
    }
    .into();
    unsafe { RegisterDragDrop(window, &target)? }
    Ok(Registration(window))
}

fn effect(out: *mut DROPEFFECT) -> Result<bool> {
    if out.is_null() {
        return Err(E_POINTER.into());
    }
    let copy = unsafe { out.read() }.contains(DROPEFFECT_COPY);
    unsafe {
        out.write(if copy {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        })
    }
    Ok(copy)
}

impl Target_Impl {
    fn point_to(&self, key: Option<String>) {
        let mut pointed = lock(&self.pointed);
        if *pointed != key {
            *pointed = key.clone();
            drop(pointed);
            (self.over)(key);
        }
    }

    fn effect(&self, at: POINTL, out: *mut DROPEFFECT, release: bool) -> Result<Option<String>> {
        let copy = effect(out)?;
        // Even a move-only drag can bring a window to the front.
        let key = match &self.hit {
            None => copy.then(String::new),
            Some(hit) if copy || !release => hit(at),
            Some(_) => None,
        };
        if key.is_none() {
            unsafe { out.write(DROPEFFECT_NONE) }
        }
        Ok(key)
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        _: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        out: *mut DROPEFFECT,
    ) -> Result<()> {
        // On release the foreground can already be the drawer. Remember
        // the previous app while it is still carrying the selection.
        if self.hit.is_none() {
            *lock(&self.origin) = Destination::remember(unsafe { GetForegroundWindow() });
        }
        self.point_to(self.effect(*at, out, false)?);
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, at: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        self.point_to(self.effect(*at, out, false)?);
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.point_to(None);
        Ok(())
    }
    fn Drop(
        &self,
        obj: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        out: *mut DROPEFFECT,
    ) -> Result<()> {
        self.point_to(None);
        let Some(key) = self.effect(*at, out, true)? else {
            return Ok(());
        };
        unsafe { out.write(DROPEFFECT_NONE) }
        let object = AgileReference::new(obj.as_ref().ok_or(E_POINTER)?)?;
        let from = std::mem::take(&mut *lock(&self.origin));
        let receive = self.receive.clone();
        let files_only = self.hit.is_some();
        std::thread::Builder::new()
            .name("drop".into())
            .spawn(move || {
                let read = || {
                    let _ole = Apartment::enter().ok()?;
                    let object = object.resolve().ok()?;
                    let content = if files_only {
                        read_files(&object)
                    } else {
                        read_content(&object)
                    }?;
                    let source = match content {
                        Content::Files(_) => String::new(),
                        _ => from
                            .window()
                            .map(|w| crate::windows::Program::of(w).short_name())
                            .unwrap_or_default(),
                    };
                    Some((content, source))
                };
                receive(key, read());
            })
            .map_err(Error::from)?;
        unsafe { out.write(DROPEFFECT_COPY) }
        Ok(())
    }
}

fn format(id: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: id,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

struct Medium(STGMEDIUM);
impl Drop for Medium {
    fn drop(&mut self) {
        unsafe { ReleaseStgMedium(&mut self.0) }
    }
}

fn block(object: &IDataObject, id: u16, limit: usize) -> Option<Vec<u8>> {
    if id == 0 {
        return None;
    }
    unsafe {
        let value = Medium(object.GetData(&format(id)).ok()?);
        if value.0.tymed != TYMED_HGLOBAL.0 as u32 {
            return None;
        }
        let memory = value.0.u.hGlobal;
        let size = GlobalSize(memory);
        if size == 0 || size > limit {
            return None;
        }
        let ptr = GlobalLock(memory);
        if ptr.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(ptr.cast::<u8>(), size).to_vec();
        let _ = GlobalUnlock(memory);
        Some(bytes)
    }
}

fn read_files(object: &IDataObject) -> Option<Content> {
    block(object, CF_HDROP.0, MOST_TEXT)
        .map(|b| formats::files_in(&b))
        .filter(|p| !p.is_empty())
        .map(|paths| Content::Files(paths.into()))
}

fn read_content(object: &IDataObject) -> Option<Content> {
    if let Some(files) = read_files(object) {
        return Some(files);
    }
    let formats = Formats::new();
    let bytes = |id, limit| block(object, id, limit);
    if let Some(file) = bytes(formats.png as u16, MOST_PICTURE)
        && let Some(image) = Found::Picture(file).finished()
    {
        return Some(image);
    }
    for id in [CF_DIBV5.0, CF_DIB.0] {
        if let Some(bmp) = bytes(id, MOST_PICTURE).and_then(|bytes| formats::bitmap_file(&bytes))
            && let Some(image) = Found::Bitmap(bmp).finished()
        {
            return Some(image);
        }
    }
    let url = unsafe { RegisterClipboardFormatW(CFSTR_INETURLW) } as u16;
    let content = bytes(url, MOST_TEXT).or_else(|| bytes(CF_UNICODETEXT.0, MOST_TEXT))?;
    let letters: Vec<_> = content
        .as_chunks::<2>()
        .0
        .iter()
        .map(|n| u16::from_le_bytes(*n))
        .collect();
    let text = crate::text::until_end(&letters);
    let html = bytes(formats.page as u16, MOST_TEXT);
    let html = html.as_deref().map(String::from_utf8_lossy);
    (!text.trim().is_empty()).then(|| Content::of_text(&text, html.as_deref()))
}

/// Optional diagnostics for a hosted desktop. No content or window names.
pub fn trace(event: impl std::fmt::Display) {
    if let Some(path) = std::env::var_os("TSUTA_DRAG_TRACE")
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)
    {
        let tick = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        let _ = writeln!(file, "{tick} {event}");
    }
}

#[implement(IDropSource)]
struct Source(AtomicBool);
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if !self.0.swap(true, Ordering::Relaxed) {
            trace(format_args!("first keys={}", keys.0));
        }
        if escape.as_bool() || keys.contains(MK_RBUTTON) || CANCELLED.get() {
            trace("cancel");
            DRAGDROP_S_CANCEL
        } else if keys.contains(MK_LBUTTON) {
            S_OK
        } else {
            trace("release");
            DRAGDROP_S_DROP
        }
    }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

fn contents_id() -> u16 {
    static ID: OnceLock<u16> = OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterClipboardFormatW(CFSTR_FILECONTENTS) } as u16)
}

fn advertised(id: u16) -> FORMATETC {
    let mut offer = format(id);
    if id == contents_id() {
        offer.lindex = 0; // the only file in the descriptor
        offer.tymed |= TYMED_ISTREAM.0 as u32;
    }
    offer
}

#[implement(IDataObject)]
struct Offered(Vec<(u16, Vec<u8>)>);

impl Offered {
    fn get(&self, asked: *const FORMATETC) -> Option<&[u8]> {
        let f = unsafe { asked.as_ref() }?;
        let offer = advertised(f.cfFormat);
        if f.tymed & offer.tymed == 0
            || f.dwAspect != offer.dwAspect
            || (f.cfFormat == contents_id() && f.lindex != 0)
        {
            return None;
        }
        self.0
            .iter()
            .find(|(id, _)| *id == f.cfFormat)
            .map(|(_, bytes)| bytes.as_slice())
    }
}

impl IDataObject_Impl for Offered_Impl {
    fn GetData(&self, asked: *const FORMATETC) -> Result<STGMEDIUM> {
        let bytes = self.get(asked).ok_or(DV_E_FORMATETC)?;
        unsafe {
            let f = &*asked;
            trace(format_args!(
                "get format={} index={} media={}",
                f.cfFormat, f.lindex, f.tymed
            ));
            if f.cfFormat == contents_id() && f.tymed & TYMED_ISTREAM.0 as u32 != 0 {
                // Each reader starts at zero and owns its stream through ReleaseStgMedium.
                let stream = SHCreateMemStream(Some(bytes)).ok_or(E_OUTOFMEMORY)?;
                return Ok(STGMEDIUM {
                    tymed: TYMED_ISTREAM.0 as u32,
                    u: STGMEDIUM_0 {
                        pstm: std::mem::ManuallyDrop::new(Some(stream)),
                    },
                    ..Default::default()
                });
            }
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let ptr = GlobalLock(memory);
            if ptr.is_null() {
                let _ = GlobalFree(Some(memory));
                return Err(E_OUTOFMEMORY.into());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast(), bytes.len());
            let _ = GlobalUnlock(memory);
            Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: memory },
                ..Default::default()
            })
        }
    }
    fn QueryGetData(&self, asked: *const FORMATETC) -> HRESULT {
        if self.get(asked).is_some() {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }
    fn EnumFormatEtc(&self, direction: u32) -> Result<IEnumFORMATETC> {
        if direction != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        let formats: Vec<_> = self.0.iter().map(|(id, _)| advertised(*id)).collect();
        unsafe { SHCreateStdEnumFmtEtc(&formats) }
    }
    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }
    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

/// Prepare bytes on a worker. The COM objects and the drag loop belong to
/// the window thread that received the original button press.
pub struct Offer(Vec<(u16, Vec<u8>)>);

// A short, single Windows path component. Don't put URL credentials or query
// strings in the name when the drawer has no friendly link title.
fn file_name(text: &str, title: Option<&str>) -> String {
    let label = match title {
        Some(label) if label == text || label.trim().is_empty() => text
            .split_once("://")
            .map_or(text, |(_, rest)| rest)
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default()
            .rsplit('@')
            .next()
            .unwrap_or_default(),
        Some(label) => label,
        None => text,
    };
    let clean: String = label
        .trim()
        .chars()
        .take(64)
        .map(|ch| match ch {
            '\0'..='\u{1f}'
            | '<'
            | '>'
            | ':'
            | '"'
            | '/'
            | '\\'
            | '|'
            | '?'
            | '*'
            | '\u{202a}'..='\u{202e}' => ' ',
            _ => ch,
        })
        .collect();
    let words = clean
        .split_whitespace()
        .take(8)
        .collect::<Vec<_>>()
        .join(" ");
    let mut name = words.trim_matches([' ', '.']).to_owned();
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if name.is_empty() {
        name.push_str(if title.is_some() { "Link" } else { "Text" });
    } else if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (matches!(stem.get(..3), Some("COM" | "LPT"))
        && matches!(
            stem.get(3..),
            Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        ))
    {
        name.insert(0, '_');
    }
    name.push_str(if title.is_some() { ".url" } else { ".txt" });
    name
}

fn descriptor(name: &str, size: usize) -> Vec<u8> {
    let mut filename = [0; 260];
    for (unit, slot) in name.encode_utf16().zip(&mut filename[..259]) {
        *slot = unit;
    }
    let group = FILEGROUPDESCRIPTORW {
        cItems: 1,
        fgd: [FILEDESCRIPTORW {
            dwFlags: (FD_UNICODE.0 | FD_ATTRIBUTES.0 | FD_FILESIZE.0) as u32,
            dwFileAttributes: FILE_ATTRIBUTE_NORMAL.0,
            nFileSizeHigh: (size as u64 >> 32) as u32,
            nFileSizeLow: size as u32,
            cFileName: filename,
            ..Default::default()
        }],
    };
    // Both shell structs are packed, with all fields initialized above.
    unsafe {
        std::slice::from_raw_parts(
            (&raw const group).cast::<u8>(),
            size_of::<FILEGROUPDESCRIPTORW>(),
        )
        .to_vec()
    }
}

/// The drawer retains plain text and link titles, no source HTML. The editor
/// gets Unicode text and the shell gets a virtual file, never our private path.
pub fn writing(text: &str, link_title: Option<&str>) -> Offer {
    // The caller normally supplies a validated, single-line address. An
    // older or damaged entry must not add fields to an Internet shortcut.
    let link_title = link_title.filter(|_| {
        !text.contains(char::is_control)
            && matches!(Content::of_text(text, None), Content::Link { .. })
    });
    let wide: Vec<_> = text
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut data = vec![(CF_UNICODETEXT.0, wide)];
    let bytes = if link_title.is_some() {
        let url = unsafe { RegisterClipboardFormatW(CFSTR_INETURLW) } as u16;
        if url != 0 {
            data.push((url, data[0].1.clone()));
        }
        format!("[InternetShortcut]\r\nURL={text}\r\n").into_bytes()
    } else {
        text.as_bytes().to_vec()
    };
    let id = unsafe { RegisterClipboardFormatW(CFSTR_FILEDESCRIPTORW) } as u16;
    if id != 0 && contents_id() != 0 {
        data.push((id, descriptor(&file_name(text, link_title), bytes.len())));
        data.push((contents_id(), bytes));
    }
    Offer(data)
}

pub fn files(paths: &[PathBuf], png: Option<Vec<u8>>) -> Offer {
    let mut data = Vec::new();
    if let Some(file) = png {
        let _ole = Apartment::enter().ok();
        if let Ok(picture) = crate::Picture::decode(&file, u32::MAX) {
            data.push((CF_DIB.0, formats::plain_bitmap(&picture)));
        }
        data.push((Formats::new().png as u16, file));
    }
    if !paths.is_empty() {
        data.push((CF_HDROP.0, formats::file_list(paths)));
    }
    Offer(data)
}

thread_local! {
    static WATCH: Cell<Option<(usize, Option<HANDLE>)>> = const { Cell::new(None) };
    static CANCELLED: Cell<bool> = const { Cell::new(false) };
}

fn held() -> bool {
    unsafe {
        let button = if GetSystemMetrics(SM_SWAPBUTTON) == 0 {
            VK_LBUTTON
        } else {
            VK_RBUTTON
        };
        GetAsyncKeyState(button.0.into()) < 0
    }
}

/// Wake only the current OLE loop, without sending input to any window.
fn motion(buttons: u32) -> Result<()> {
    unsafe {
        PostThreadMessageW(
            GetCurrentThreadId(),
            WM_MOUSEMOVE,
            WPARAM(buttons as usize),
            LPARAM(0),
        )
    }
}

pub fn cancel() {
    if WATCH.get().is_some() {
        CANCELLED.set(true);
        let _ = motion(0);
    }
}

// OLE runs a nested message loop. The outer loop cannot see the shutdown
// event until this one ends. Leave the auto-reset event set for its owner.
unsafe extern "system" fn check(_: HWND, _: u32, timer: usize, _: u32) {
    if let Some((active, quit)) = WATCH.get()
        && timer == active
    {
        if let Some(event) = quit
            && unsafe { WaitForSingleObject(event, 0) } == WAIT_OBJECT_0
        {
            let _ = unsafe { SetEvent(event) };
            cancel();
        } else if !held() {
            // A lost button-up (e.g. session switch) must not leave OLE waiting.
            cancel();
        }
    }
}

impl Offer {
    /// Files are only copied. Some editors take a text only as a move, and the
    /// drawer keeps its own copy whatever the target answers.
    fn allowed(&self) -> DROPEFFECT {
        if self.0.iter().any(|(id, _)| *id == CF_HDROP.0) {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_COPY | DROPEFFECT_MOVE
        }
    }

    pub fn carry(self, quit: Option<HANDLE>) -> Result<()> {
        if !held() {
            trace("released before ole");
            return Ok(());
        }
        self.run(quit).map(|_| ())
    }

    fn run(self, quit: Option<HANDLE>) -> Result<(HRESULT, DROPEFFECT)> {
        let _ole = Apartment::enter()?;
        let allowed = self.allowed();
        let object: IDataObject = Offered(self.0).into();
        let mut effect = DROPEFFECT_NONE;
        // OLE can spin before its first source callback when entered from
        // a worker completion with no mouse message. Seed the current queue
        // even if the pointer is stationary over its destination.
        motion(MK_LBUTTON.0)?;
        let timer = unsafe { SetTimer(None, 0, 200, Some(check)) };
        if timer == 0 {
            return Err(Error::from_thread());
        }
        WATCH.set(Some((timer, quit)));
        CANCELLED.set(false);
        trace("ole start");
        let result = unsafe {
            DoDragDrop(
                &object,
                &IDropSource::from(Source(AtomicBool::new(false))),
                allowed,
                &mut effect,
            )
        };
        WATCH.set(None);
        let _ = unsafe { KillTimer(None, timer) };
        trace(format_args!(
            "ole end result={result:?} effect={}",
            effect.0
        ));
        result.ok().map(|_| (result, effect))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn private_desktop() {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetThreadDesktop(thread: u32) -> isize;
            fn GetUserObjectInformationW(
                handle: isize,
                item: i32,
                name: *mut u16,
                size: u32,
                needed: *mut u32,
            ) -> i32;
        }
        let expected = std::env::var("TSUTA_LIVE_DESKTOP").unwrap();
        assert!(expected.starts_with("TsutaLive-"));
        let mut actual = [0u16; 256];
        unsafe {
            let desk = GetThreadDesktop(GetCurrentThreadId());
            assert_ne!(
                GetUserObjectInformationW(desk, 2, actual.as_mut_ptr(), 512, std::ptr::null_mut()),
                0
            );
        }
        assert_eq!(crate::text::until_end(&actual), expected);
    }

    #[test]
    #[ignore = "Real Windows shell drop target on an unswitched private test desktop only"]
    fn a_shell_folder_accepts_virtual_text_and_links() {
        use windows::Win32::UI::Shell::{BHID_SFUIObject, IShellItem, SHCreateItemFromParsingName};
        private_desktop();
        let _ole = Apartment::enter().unwrap();
        let dir = std::env::temp_dir().join(format!("tsuta-virtual-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let folder: IShellItem =
            unsafe { SHCreateItemFromParsingName(&HSTRING::from(dir.as_os_str()), None) }.unwrap();
        for (offer, name, contents) in [
            (
                writing("Greenhouse 온실", None),
                "Greenhouse 온실.txt",
                "Greenhouse 온실",
            ),
            (
                writing("https://example.org/", Some("First crop")),
                "First crop.url",
                "[InternetShortcut]\r\nURL=https://example.org/\r\n",
            ),
        ] {
            let data: IDataObject = Offered(offer.0).into();
            let mut effect = DROPEFFECT_COPY;
            unsafe {
                let target: IDropTarget = folder.BindToHandler(None, &BHID_SFUIObject).unwrap();
                target
                    .DragEnter(&data, MK_LBUTTON, POINTL::default(), &mut effect)
                    .unwrap();
                assert_eq!(effect, DROPEFFECT_COPY);
                target
                    .Drop(&data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut effect)
                    .unwrap();
            }
            assert_eq!(std::fs::read(dir.join(name)).unwrap(), contents.as_bytes());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "Real OLE modal loops on an unswitched private test desktop only"]
    fn the_drag_loop_ends_on_refusal_escape_lost_input_and_quit() {
        use windows::Win32::System::Threading::CreateEventW;
        private_desktop();
        let _ole = Apartment::enter().unwrap();
        let item = || writing("test", None);
        assert!(!held());
        item().carry(None).unwrap(); // button released during preparation
        let event = unsafe { CreateEventW(None, false, true, None) }.unwrap();
        for (msg, quit, outcome) in [
            // Start on an empty queue, with nothing else to wake OLE.
            (0, None, DRAGDROP_S_CANCEL),
            (0, Some(event), DRAGDROP_S_CANCEL),
            (WM_LBUTTONUP, None, DRAGDROP_S_DROP),
            (WM_KEYDOWN, None, DRAGDROP_S_CANCEL),
        ] {
            // Simulate only this queue's state. No input on the user's desktop.
            let mut state = [0; 256];
            state[VK_LBUTTON.0 as usize] = 128;
            unsafe { SetKeyboardState(&state) }.unwrap();
            if msg != 0 {
                let key = if msg == WM_KEYDOWN {
                    VK_ESCAPE.0 as usize
                } else {
                    0
                };
                unsafe { PostThreadMessageW(GetCurrentThreadId(), msg, WPARAM(key), LPARAM(0)) }
                    .unwrap();
            }
            let (result, effect) = item().run(quit).unwrap();
            assert_eq!(result, outcome);
            assert_eq!(effect, DROPEFFECT_NONE);
            assert!(WATCH.get().is_none());
        }
        unsafe {
            assert_eq!(WaitForSingleObject(event, 0), WAIT_OBJECT_0);
            CloseHandle(event).unwrap();
        }
    }

    #[test]
    fn writing_offers_text_and_virtual_files_without_a_private_path() {
        let _ole = Apartment::enter().unwrap();
        for (text, title, name, contents) in [
            ("leaf 온실", None, "leaf 온실.txt", "leaf 온실"),
            (
                "https://example.org/",
                Some("First crop"),
                "First crop.url",
                "[InternetShortcut]\r\nURL=https://example.org/\r\n",
            ),
        ] {
            let offer = std::thread::spawn(move || writing(text, title))
                .join()
                .unwrap();
            assert_eq!(offer.allowed(), DROPEFFECT_COPY | DROPEFFECT_MOVE);
            let object: IDataObject = Offered(offer.0).into();
            unsafe {
                let list = object.EnumFormatEtc(DATADIR_GET.0 as u32).unwrap();
                let mut one = [FORMATETC::default()];
                let mut ids = Vec::new();
                while list.Next(&mut one, None) == S_OK {
                    object.QueryGetData(&one[0]).ok().unwrap();
                    ids.push(one[0].cfFormat);
                }
                assert_eq!(ids[0], CF_UNICODETEXT.0);
                assert!(!ids.contains(&CF_HDROP.0));
                assert!(object.QueryGetData(&format(CF_HDROP.0)).is_err());
                assert!(object.GetData(&format(CF_HDROP.0)).is_err());
                let wide: Vec<_> = text
                    .encode_utf16()
                    .chain([0])
                    .flat_map(u16::to_le_bytes)
                    .collect();
                assert!(
                    block(&object, CF_UNICODETEXT.0, 256)
                        .unwrap()
                        .starts_with(&wide)
                );
                let url = RegisterClipboardFormatW(CFSTR_INETURLW) as u16;
                assert_eq!(ids.contains(&url), title.is_some());
                if title.is_some() {
                    assert!(block(&object, url, 256).unwrap().starts_with(&wide));
                }
                let descriptor = RegisterClipboardFormatW(CFSTR_FILEDESCRIPTORW) as u16;
                assert!(ids.ends_with(&[descriptor, contents_id()]));
                let file = block(&object, descriptor, 1024).unwrap();
                assert!(file.len() >= size_of::<FILEGROUPDESCRIPTORW>());
                let group = file
                    .as_ptr()
                    .cast::<FILEGROUPDESCRIPTORW>()
                    .read_unaligned();
                let (count, [item]) = (group.cItems, group.fgd);
                let (filename, size) = (item.cFileName, item.nFileSizeLow);
                assert_eq!(count, 1);
                assert_eq!(crate::text::until_end(&filename), name);
                assert_eq!(size as usize, contents.len());
                let mut request = advertised(contents_id());
                request.lindex = 1;
                assert!(object.QueryGetData(&request).is_err());
                assert!(object.GetData(&request).is_err());
                request.lindex = 0;
                request.tymed = TYMED_HGLOBAL.0 as u32;
                let data = Medium(object.GetData(&request).unwrap());
                let memory = data.0.u.hGlobal;
                assert!(GlobalSize(memory) >= contents.len());
                let ptr = GlobalLock(memory);
                assert!(!ptr.is_null());
                assert_eq!(
                    std::slice::from_raw_parts(ptr.cast::<u8>(), contents.len()),
                    contents.as_bytes()
                );
                let _ = GlobalUnlock(memory);
                request.tymed = TYMED_ISTREAM.0 as u32;
                for _ in 0..2 {
                    let data = Medium(object.GetData(&request).unwrap());
                    let stream = data.0.u.pstm.as_ref().unwrap();
                    let mut bytes = [0u8; 256];
                    let mut count = 0;
                    stream
                        .Read(
                            bytes.as_mut_ptr().cast(),
                            bytes.len() as u32,
                            Some(&mut count),
                        )
                        .ok()
                        .unwrap();
                    assert_eq!(&bytes[..count as usize], contents.as_bytes());
                }
            }
        }
    }

    #[test]
    fn a_virtual_file_has_a_short_safe_name() {
        assert_eq!(
            file_name("  Greenhouse : note / 381 ", None),
            "Greenhouse note 381.txt"
        );
        assert_eq!(file_name("..\n..\t***", None), "Text.txt");
        assert_eq!(file_name("lpt1.try", None), "_lpt1.try.txt");
        let link = "https://user@example.org/field?q=test";
        assert_eq!(file_name(link, Some(link)), "example.org.url");
        assert_eq!(
            file_name(&"🍅".repeat(80), None),
            format!("{}.txt", "🍅".repeat(64))
        );
    }

    #[test]
    fn real_files_still_offer_a_copyable_file_list() {
        use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
        let _ole = Apartment::enter().unwrap();
        let path = PathBuf::from(r"C:\온실\leaf.txt");
        let offer = files(std::slice::from_ref(&path), None);
        assert_eq!(offer.allowed(), DROPEFFECT_COPY);
        let object: IDataObject = Offered(offer.0).into();
        assert!(
            matches!(read_files(&object), Some(Content::Files(paths)) if paths.as_ref() == std::slice::from_ref(&path))
        );
        unsafe {
            object.QueryGetData(&format(CF_HDROP.0)).ok().unwrap();
            let files = Medium(object.GetData(&format(CF_HDROP.0)).unwrap());
            let drop = HDROP(files.0.u.hGlobal.0);
            assert_eq!(DragQueryFileW(drop, u32::MAX, None), 1);
            let mut name = [0u16; 80];
            let count = DragQueryFileW(drop, 0, Some(&mut name));
            assert_eq!(
                String::from_utf16(&name[..count as usize]).unwrap(),
                path.to_string_lossy()
            );
        }
    }

    #[test]
    fn drops_read_unicode_links_and_files_without_a_clipboard() {
        let _ole = Apartment::enter().unwrap();
        let wide = |s: &str| {
            s.encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>()
        };
        let read =
            |id: u16, bytes: Vec<u8>| read_content(&IDataObject::from(Offered(vec![(id, bytes)])));
        assert_eq!(
            read(CF_UNICODETEXT.0, wide("바질")),
            Some(Content::Text("바질".into()))
        );
        let url = unsafe { RegisterClipboardFormatW(CFSTR_INETURLW) } as u16;
        assert!(matches!(
            read(url, wide("https://example.org/")),
            Some(Content::Link { .. })
        ));
        let files = vec![PathBuf::from(r"C:\온실 일\기록.xlsx")];
        assert_eq!(
            read(CF_HDROP.0, formats::file_list(&files)),
            Some(Content::Files(files.into()))
        );
        let mut allowed = DROPEFFECT_MOVE;
        assert!(!effect(&mut allowed).unwrap());
        assert_eq!(allowed, DROPEFFECT_NONE);
        allowed = DROPEFFECT_MOVE | DROPEFFECT_COPY;
        assert!(effect(&mut allowed).unwrap());
        assert_eq!(allowed, DROPEFFECT_COPY);
    }
}
