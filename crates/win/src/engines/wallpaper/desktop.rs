//! Windows and the image encoder, used only on the worker.

use super::{Desktop, Monitor, Result, Slideshow, Style};
use crate::{assets, scenery::Scene};
use std::path::Path;
use windows::Win32::Foundation::{COLORREF, GENERIC_WRITE};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, PWSTR};

pub(super) fn open() -> Result<IDesktopWallpaper> {
    Ok(unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)? })
}

fn take(words: PWSTR) -> Result<String> {
    if words.is_null() {
        return Ok(String::new());
    }
    unsafe {
        let value = words.to_string();
        CoTaskMemFree(Some(words.0.cast()));
        Ok(value?)
    }
}

impl Desktop for IDesktopWallpaper {
    fn monitors(&self) -> Result<Vec<Monitor>> {
        let mut all = Vec::new();
        unsafe {
            for index in 0..self.GetMonitorDevicePathCount()? {
                let id = take(self.GetMonitorDevicePathAt(index)?)?;
                let name = HSTRING::from(&id);
                let rect = self.GetMonitorRECT(&name)?;
                let width = (rect.right - rect.left).max(0) as u32;
                let height = (rect.bottom - rect.top).max(0) as u32;
                let path = take(self.GetWallpaper(&name)?)?.into();
                all.push(Monitor { id, width, height, path });
            }
        }
        Ok(all)
    }

    fn style(&self) -> Result<Style> {
        unsafe {
            let position = self.GetPosition()?.0;
            let colour = self.GetBackgroundColor()?.0;
            let slideshow = if self.GetStatus()?.0 & DSS_SLIDESHOW.0 != 0 {
                let array = self.GetSlideshow()?;
                let mut items = Vec::new();
                for index in 0..array.GetCount()? {
                    items.push(take(array.GetItemAt(index)?.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING)?)?);
                }
                let (mut options, mut milliseconds) = (DESKTOP_SLIDESHOW_OPTIONS::default(), 0);
                self.GetSlideshowOptions(&mut options, &mut milliseconds)?;
                Some(Slideshow { items, options: options.0, milliseconds })
            } else {
                None
            };
            Ok(Style { position, colour, slideshow })
        }
    }

    fn set(&mut self, id: &str, path: &Path) -> Result<()> {
        unsafe { self.SetWallpaper(&HSTRING::from(id), &HSTRING::from(path))? };
        Ok(())
    }

    fn position(&mut self, position: i32) -> Result<()> {
        unsafe { self.SetPosition(DESKTOP_WALLPAPER_POSITION(position))? };
        Ok(())
    }

    fn colour(&mut self, colour: u32) -> Result<()> {
        unsafe { self.SetBackgroundColor(COLORREF(colour))? };
        Ok(())
    }

    fn slideshow(&mut self, show: &Slideshow) -> Result<()> {
        struct Items(Vec<*const Common::ITEMIDLIST>);
        impl Drop for Items {
            fn drop(&mut self) {
                for item in &self.0 {
                    unsafe { CoTaskMemFree(Some(item.cast())) };
                }
            }
        }
        let mut items = Items(Vec::new());
        unsafe {
            for name in &show.items {
                let mut item = std::ptr::null_mut();
                SHParseDisplayName(&HSTRING::from(name), None, &mut item, 0, None)?;
                items.0.push(item);
            }
            self.SetSlideshow(&SHCreateShellItemArrayFromIDLists(&items.0)?)?;
            self.SetSlideshowOptions(DESKTOP_SLIDESHOW_OPTIONS(show.options), show.milliseconds)?;
        }
        Ok(())
    }
}

pub(super) fn paint(path: &Path, scene: Scene, width: u32, height: u32) -> Result<()> {
    let fresh = path.with_extension("new");
    if let Some(bytes) = assets::exact(scene, width, height) {
        std::fs::write(&fresh, bytes)?;
        std::fs::rename(fresh, path)?;
        return Ok(());
    }
    let picture = assets::wallpaper(scene, width, height)?;
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(fresh.as_path()), GENERIC_WRITE.0)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or("no frame")?;
        frame.Initialize(None)?;
        frame.SetSize(width, height)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WritePixels(height, width * 4, &picture.pixels)?;
        frame.Commit()?;
        encoder.Commit()?;
    }
    std::fs::rename(fresh, path)?;
    Ok(())
}
