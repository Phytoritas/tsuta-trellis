//! Fonts that travel with the program. They are used from memory or from a file of the program and never installed.

use std::path::Path;
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{HSTRING, IUnknown, Interface, Result};

/// Where the bytes of a font are.
#[derive(Clone, Copy, Debug)]
pub enum FontFile<'a> {
    /// Plain font in the program file. Windows reads the pages that are needed and can drop them again.
    Plain(&'static [u8]),
    /// WOFF2 in the program file, unpacked into memory.
    Packed(&'static [u8]),
    /// Plain font on the disk.
    Stored(&'a Path),
}

/// One family, ready to be written with.
pub struct Fonts {
    collection: IDWriteFontCollection,
    family: HSTRING,
    /// Holds the bytes for as long as the fonts are used.
    _loader: Loader,
}

struct Loader(IDWriteFactory5, IDWriteInMemoryFontFileLoader);

impl Drop for Loader {
    fn drop(&mut self) {
        let _ = unsafe { self.0.UnregisterFontFileLoader(&self.1) };
    }
}

impl Loader {
    /// The bytes stay where they are, the owner keeps them there.
    fn file(&self, bytes: &[u8], owner: &IUnknown) -> Result<IDWriteFontFile> {
        unsafe { self.1.CreateInMemoryFontFileReference(&self.0, bytes.as_ptr().cast(), bytes.len() as u32, owner) }
    }
}

impl Fonts {
    /// Reads the files of one family.
    pub fn new(dwrite: &IDWriteFactory3, files: &[FontFile]) -> Result<Fonts> {
        unsafe {
            let factory: IDWriteFactory5 = dwrite.cast()?;
            let memory = factory.CreateInMemoryFontFileLoader()?;
            factory.RegisterFontFileLoader(&memory)?;
            let loader = Loader(factory, memory);
            let builder = loader.0.CreateFontSetBuilder()?;
            for file in files {
                let file = match file {
                    FontFile::Plain(bytes) => loader.file(bytes, &loader.0.cast()?)?,
                    FontFile::Packed(bytes) => {
                        let stream = unpacked(&loader.0, bytes)?;
                        loader.file(content(&stream)?, &stream.cast()?)?
                    }
                    FontFile::Stored(path) => loader.0.CreateFontFileReference(&HSTRING::from(*path), None)?,
                };
                builder.AddFontFile(&file)?;
            }
            let collection = loader.0.CreateFontCollectionFromFontSet(&builder.CreateFontSet()?)?;
            let collection: IDWriteFontCollection = collection.cast()?;
            let names = collection.GetFontFamily(0)?.GetFamilyNames()?;
            let mut name = vec![0u16; names.GetStringLength(0)? as usize + 1];
            names.GetString(0, &mut name)?;
            let family = HSTRING::from_wide(&name[..name.len() - 1]);
            Ok(Fonts { collection, family, _loader: loader })
        }
    }

    pub fn collection(&self) -> &IDWriteFontCollection {
        &self.collection
    }

    pub fn family(&self) -> &HSTRING {
        &self.family
    }

    /// Whether the font can write a letter. Others are borrowed from the fonts of Windows, letter by letter.
    pub fn has(&self, letter: char) -> bool {
        let font = || unsafe { self.collection.GetFontFamily(0)?.GetFont(0)?.HasCharacter(letter.into()) };
        font().is_ok_and(|has| has.as_bool())
    }
}

/// Unpacks a WOFF2 file, for a program that keeps the plain font on the disk.
pub fn unpack(dwrite: &IDWriteFactory3, bytes: &[u8]) -> Result<Vec<u8>> {
    let stream = unpacked(&dwrite.cast()?, bytes)?;
    Ok(unsafe { content(&stream)? }.to_vec())
}

fn unpacked(factory: &IDWriteFactory5, bytes: &[u8]) -> Result<IDWriteFontFileStream> {
    unsafe { factory.UnpackFontFile(DWRITE_CONTAINER_TYPE_WOFF2, bytes.as_ptr().cast(), bytes.len() as u32) }
}

/// # Safety
/// The bytes are gone once nobody holds the stream any more.
unsafe fn content<'a>(stream: &IDWriteFontFileStream) -> Result<&'a [u8]> {
    unsafe {
        let length = stream.GetFileSize()?;
        let (mut start, mut context) = (std::ptr::null_mut(), std::ptr::null_mut());
        stream.ReadFileFragment(&mut start, 0, length, &mut context)?;
        if start.is_null() {
            return Err(E_INVALIDARG.into());
        }
        Ok(std::slice::from_raw_parts(start.cast(), length as usize))
    }
}
