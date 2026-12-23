//! The WinRT renderer reads a memory stream. A page is closed after the
//! asynchronous draw has completed, even if decoding the output then fails.
use crate::api::*;
use std::time::{Duration, Instant};
use windows::{Data::Pdf::*, Graphics::Imaging::*, Storage::Streams::*};

fn load(bytes: &[u8]) -> windows::core::Result<PdfDocument> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    PdfDocument::LoadFromStreamAsync(&stream)?.join()
}
pub(super) fn open(bytes: &[u8]) -> Result<Box<dyn Document>, Trouble> {
    let pdf = load(bytes).map_err(|e| {
        if matches!(e.code().0 as u32, 0x8007052b | 0x80070056)
            || bytes.windows(8).any(|w| w == b"/Encrypt")
        {
            Trouble::Locked
        } else {
            Trouble::Broken
        }
    })?;
    let count = pdf.PageCount().map_err(|_| Trouble::Broken)?;
    if count == 0 || count > 1_000_000 {
        return Err(Trouble::Broken);
    }
    let mut book = Pdf {
        pdf,
        count,
        sizes: Vec::new(),
    };
    book.next();
    Ok(Box::new(book))
}
struct Pdf {
    pdf: PdfDocument,
    count: u32,
    sizes: Vec<(f32, f32)>,
}
struct Page(PdfPage);
impl Drop for Page {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}
impl Pdf {
    fn next(&mut self) {
        let dimensions = self
            .pdf
            .GetPage(self.sizes.len() as u32)
            .ok()
            .map(Page)
            .and_then(|p| p.0.Size().ok())
            .map(|s| (s.Width * 0.75, s.Height * 0.75))
            .filter(|(w, h)| *w > 0. && *h > 0.)
            .unwrap_or((595., 842.));
        self.sizes.push(dimensions);
    }
    fn raster(&self, page: u32, width: u32) -> windows::core::Result<Picture> {
        let page = Page(self.pdf.GetPage(page)?);
        let stream = InMemoryRandomAccessStream::new()?;
        let options = PdfPageRenderOptions::new()?;
        options.SetDestinationWidth(width)?;
        let size = page.0.Size()?;
        let height = (width as f32 * size.Height / size.Width).round().max(1.) as u32;
        options.SetDestinationHeight(height)?;
        options.SetBitmapEncoderId(BitmapEncoder::BmpEncoderId()?)?;
        page.0
            .RenderWithOptionsToStreamAsync(&stream, &options)?
            .join()?;
        stream.Seek(0)?;
        let bitmap = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let transform = BitmapTransform::new()?;
        if bitmap.PixelWidth()? != width || bitmap.PixelHeight()? != height {
            transform.SetScaledWidth(width)?;
            transform.SetScaledHeight(height)?;
        }
        let pixels = bitmap
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
                &transform,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()?
            .DetachPixelData()?
            .to_vec();
        Ok(Picture {
            width,
            height,
            pixels,
        })
    }
}
impl Document for Pdf {
    fn sizes(&self) -> &[(f32, f32)] {
        &self.sizes
    }
    fn more(&mut self) -> bool {
        let begin = Instant::now();
        while self.sizes.len() < self.count as usize && begin.elapsed() < Duration::from_millis(8) {
            self.next()
        }
        self.sizes.len() < self.count as usize
    }
    fn paper(&self) -> bool {
        true
    }
    fn draw(&mut self, page: usize, width: u32) -> Option<Picture> {
        self.raster(page as u32, width).ok()
    }
    // WinRT exposes rasterization only. Text search uses the system PDF filter.
    fn text(&mut self, _: &mut dyn FnMut(usize, &str) -> bool) {}
}

#[test]
fn page_dimensions_are_points_and_draw_width_is_physical_pixels() {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
    {
        let mut file = String::from("%PDF-1.4\n");
        let mut offsets = String::new();
        for (n, data) in [
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 210 300] /Resources <<>> >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 210] /Resources <<>> >>",
        ]
        .iter()
        .enumerate()
        {
            offsets.push_str(&format!("{:010} 00000 n \n", file.len()));
            file.push_str(&format!("{} 0 obj\n{data}\nendobj\n", n + 1));
        }
        let pos = file.len();
        file.push_str(&format!("xref\n0 5\n0000000000 65535 f \n{offsets}trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{pos}\n%%EOF\n"));
        let mut doc = open(file.as_bytes()).unwrap();
        assert_eq!(doc.sizes(), [(210., 300.)]);
        while doc.more() {}
        assert_eq!(doc.sizes()[1], (300., 210.));
        let pic = doc.draw(1, 420).unwrap();
        assert_eq!(
            (pic.width, pic.height, pic.pixels.len()),
            (420, 294, 420 * 294 * 4)
        );
        assert!(matches!(open(b"not a PDF"), Err(Trouble::Broken)));
    }
    unsafe { CoUninitialize() };
}
