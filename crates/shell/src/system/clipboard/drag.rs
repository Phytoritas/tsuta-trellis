//! A copy-only OLE exchange. The source is queried and decoded on a worker.
use super::{Content, Found, MOST_PICTURE, MOST_TEXT, formats, open::Formats};
use std::{path::PathBuf, sync::Arc};
use windows::{
    Win32::{
        Foundation::*,
        System::{
            Com::*, DataExchange::RegisterClipboardFormatW, Memory::*, Ole::*, SystemServices::*,
        },
        UI::{Shell::SHCreateStdEnumFmtEtc, WindowsAndMessaging::GetForegroundWindow},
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

type Receive = Arc<dyn Fn(Option<(Content, String)>) + Send + Sync>;
#[implement(IDropTarget)]
struct Target {
    /// Told when something that can be taken comes over the window and when it goes again.
    over: Box<dyn Fn(bool) + Send + Sync>,
    receive: Receive,
}

pub fn register(
    window: HWND,
    over: impl Fn(bool) + Send + Sync + 'static,
    receive: impl Fn(Option<(Content, String)>) + Send + Sync + 'static,
) -> Result<Registration> {
    let target: IDropTarget = Target {
        over: Box::new(over),
        receive: Arc::new(receive),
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

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        _: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        out: *mut DROPEFFECT,
    ) -> Result<()> {
        if effect(out)? {
            (self.over)(true);
        }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        effect(out).map(|_| ())
    }
    fn DragLeave(&self) -> Result<()> {
        (self.over)(false);
        Ok(())
    }
    fn Drop(
        &self,
        obj: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        out: *mut DROPEFFECT,
    ) -> Result<()> {
        (self.over)(false);
        if !effect(out)? {
            return Ok(());
        }
        unsafe { out.write(DROPEFFECT_NONE) }
        let object = AgileReference::new(obj.as_ref().ok_or(E_POINTER)?)?;
        let from = crate::WindowId::from(unsafe { GetForegroundWindow() });
        let receive = self.receive.clone();
        std::thread::Builder::new()
            .name("drawer drop".into())
            .spawn(move || {
                let read = || {
                    let _ole = Apartment::enter().ok()?;
                    let object = object.resolve().ok()?;
                    let content = read_content(&object)?;
                    let source = crate::windows::Program::of(from.handle()).short_name();
                    Some((content, source))
                };
                receive(read());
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

fn read_content(object: &IDataObject) -> Option<Content> {
    let formats = Formats::new();
    let bytes = |id, limit| block(object, id, limit);
    if let Some(paths) = bytes(CF_HDROP.0, MOST_TEXT)
        .map(|b| formats::files_in(&b))
        .filter(|p| !p.is_empty())
    {
        return Some(Content::Files(paths.into()));
    }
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
    let url = unsafe { RegisterClipboardFormatW(w!("UniformResourceLocatorW")) } as u16;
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
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

#[implement(IDataObject)]
struct Offered(Vec<(u16, Vec<u8>)>);

impl Offered {
    fn get(&self, asked: *const FORMATETC) -> Option<&[u8]> {
        let f = unsafe { asked.as_ref() }?;
        if f.tymed & TYMED_HGLOBAL.0 as u32 == 0 || f.dwAspect != DVASPECT_CONTENT.0 {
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
        let formats: Vec<_> = self.0.iter().map(|(id, _)| format(*id)).collect();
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

/// Runs on an OLE worker, until the mouse button is released.
pub fn carry(paths: &[PathBuf], text: Option<&str>, png: Option<Vec<u8>>) -> Result<()> {
    let _ole = Apartment::enter()?;
    let mut data = vec![(CF_HDROP.0, formats::file_list(paths))];
    if let Some(text) = text {
        let wide: Vec<_> = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        if matches!(Content::of_text(text, None), Content::Link { .. }) {
            data.push((
                unsafe { RegisterClipboardFormatW(w!("UniformResourceLocatorW")) } as u16,
                wide.clone(),
            ));
        }
        data.push((CF_UNICODETEXT.0, wide));
    }
    if let Some(file) = png {
        if let Ok(picture) = crate::Picture::decode(&file, u32::MAX) {
            data.push((CF_DIB.0, formats::plain_bitmap(&picture)));
        }
        data.push((Formats::new().png as u16, file));
    }
    let object: IDataObject = Offered(data).into();
    let mut effect = DROPEFFECT_NONE;
    unsafe {
        DoDragDrop(
            &object,
            &IDropSource::from(Source),
            DROPEFFECT_COPY,
            &mut effect,
        )
        .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let url = unsafe { RegisterClipboardFormatW(w!("UniformResourceLocatorW")) } as u16;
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
