use windows::Win32::Graphics::GdiPlus as gd;
struct GraphicsSession(usize);
impl GraphicsSession {
    fn start() -> Option<Self> {
        let start = gd::GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: true.into(),
            ..Default::default()
        };
        let mut token = 0;
        (unsafe { gd::GdiplusStartup(&mut token, &start, std::ptr::null_mut()) } == gd::Ok)
            .then(|| Self(token))
    }
}
impl Drop for GraphicsSession {
    fn drop(&mut self) {
        unsafe {
            gd::GdiplusShutdown(self.0);
        }
    }
}
impl Renderer {
    fn metafile(&self, data: &[u8], w: u32, h: u32) -> WinResult<Picture> {
        use std::ptr::null_mut;
        const PARGB: i32 = 0x000e200b;
        if w * h > 16_000_000 {
            return Err(windows::core::Error::empty());
        }

        let mut pixels = vec![255u8; (w * h * 4) as usize];
        self.gd
            .get_or_init(GraphicsSession::start)
            .as_ref()
            .ok_or_else(windows::core::Error::empty)?;
        let mut meta = null_mut();
        let mut bitmap = null_mut();
        let mut graphics = null_mut();
        unsafe {
            let stream = self.wic.CreateStream()?;
            stream.InitializeFromMemory(data)?;
            use windows::Win32::Graphics::Gdi::{DeleteEnhMetaFile, SetEnhMetaFileBits};
            let loaded = if data.get(40..44) == Some(b" EMF") {
                let handle = SetEnhMetaFileBits(data);
                if handle.is_invalid() {
                    false
                } else if gd::GdipCreateMetafileFromEmf(handle, true, &mut meta) != gd::Ok {
                    let _ = DeleteEnhMetaFile(Some(handle));
                    false
                } else {
                    true
                }
            } else {
                gd::GdipCreateMetafileFromStream(&stream, &mut meta) == gd::Ok
            };
            let success = loaded
                && gd::GdipCreateBitmapFromScan0(
                    w as i32,
                    h as i32,
                    (4 * w) as i32,
                    PARGB,
                    Some(pixels.as_mut_ptr()),
                    &mut bitmap,
                ) == gd::Ok
                && gd::GdipGetImageGraphicsContext(bitmap.cast(), &mut graphics) == gd::Ok
                && gd::GdipDrawImageRectI(graphics, meta.cast(), 0, 0, w as i32, h as i32)
                    == gd::Ok;
            if !graphics.is_null() {
                gd::GdipDeleteGraphics(graphics);
            }
            if !bitmap.is_null() {
                gd::GdipDisposeImage(bitmap.cast());
            }
            if !meta.is_null() {
                gd::GdipDisposeImage(meta.cast());
            }
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
            if !success {
                return Err(windows::core::Error::empty());
            }
            Ok(Picture {
                width: w,
                height: h,
                pixels,
            })
        }
    }
}
