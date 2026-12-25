//! Change a set of values and its undo record in the same registry transaction.
//! Closing the handle without committing rolls everything back.
use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, HANDLE};
use windows::Win32::Storage::FileSystem::{CommitTransaction, CreateTransaction};
use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, PCWSTR, Result};

pub(super) struct Transaction {
    root: HKEY,
    handle: HANDLE,
}

impl Drop for Transaction {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

/// Keep even unexpanded strings, empty strings and unnamed binary data exactly as they were.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(super) struct Value(pub u32, pub Vec<u8>);

impl Value {
    pub fn text(text: &str) -> Self {
        Self(REG_SZ.0, text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect())
    }

    pub fn string(&self) -> Option<String> {
        let (pairs, remainder) = self.1.as_chunks::<2>();
        if self.0 != REG_SZ.0 || !remainder.is_empty() {
            return None;
        }
        let units: Vec<_> = pairs.iter().copied().map(u16::from_le_bytes).collect();
        String::from_utf16(units.strip_suffix(&[0])?).ok()
    }
}

pub(super) type Place = (&'static str, &'static str);

impl Transaction {
    pub fn begin(root: HKEY) -> Result<Self> {
        let handle = unsafe { CreateTransaction(std::ptr::null_mut(), std::ptr::null_mut(), 0, 0, 0, 0, PCWSTR::null())? };
        Ok(Self { root, handle })
    }

    pub fn commit(self) -> Result<()> {
        unsafe { CommitTransaction(self.handle) }
    }

    fn open(&self, path: &str, rights: REG_SAM_FLAGS) -> Result<Option<Key>> {
        let mut key = HKEY::default();
        let result = unsafe { RegOpenKeyTransactedW(self.root, &HSTRING::from(path), None, rights, &mut key, self.handle, None) };
        if result == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        result.ok()?;
        Ok(Some(Key(key)))
    }

    pub fn read(&self, (path, name): Place) -> Result<Option<Value>> {
        let Some(key) = self.open(path, KEY_QUERY_VALUE)? else { return Ok(None) };
        let name = HSTRING::from(name);
        let (mut kind, mut size) = (REG_NONE, 0);
        unsafe {
            let result = RegQueryValueExW(key.0, &name, None, Some(&mut kind), None, Some(&mut size));
            if result == ERROR_FILE_NOT_FOUND {
                return Ok(None);
            }
            result.ok()?;
            let mut bytes = vec![0; size as usize];
            RegQueryValueExW(key.0, &name, None, Some(&mut kind), Some(bytes.as_mut_ptr()), Some(&mut size)).ok()?;
            bytes.truncate(size as usize);
            Ok(Some(Value(kind.0, bytes)))
        }
    }

    /// Remember which keys can be removed once empty. A path can have several missing parents.
    pub fn create(&self, path: &str, made: &mut Vec<String>) -> Result<()> {
        if self.open(path, KEY_QUERY_VALUE)?.is_some() {
            return Ok(());
        }
        if let Some((parent, _)) = path.rsplit_once('\\') {
            self.create(parent, made)?;
        }
        let mut key = HKEY::default();
        let mut disposition = REG_CREATE_KEY_DISPOSITION::default();
        unsafe {
            RegCreateKeyTransactedW(
                self.root,
                &HSTRING::from(path),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut key,
                Some(&mut disposition),
                self.handle,
                None,
            )
            .ok()?;
        }
        drop(Key(key));
        if disposition == REG_CREATED_NEW_KEY && !made.iter().any(|item| item == path) {
            made.push(path.to_owned());
        }
        Ok(())
    }

    pub fn write(&self, (path, name): Place, value: Option<&Value>, made: &mut Vec<String>) -> Result<()> {
        if value.is_some() {
            self.create(path, made)?;
        }
        let Some(key) = self.open(path, KEY_SET_VALUE)? else { return Ok(()) };
        let name = HSTRING::from(name);
        unsafe {
            match value {
                Some(Value(kind, bytes)) => RegSetValueExW(key.0, &name, None, REG_VALUE_TYPE(*kind), Some(bytes)).ok(),
                None => RegDeleteValueW(key.0, &name).ok(),
            }
        }
    }

    pub fn remove_if_empty(&self, path: &str) -> Result<bool> {
        let Some(key) = self.open(path, KEY_QUERY_VALUE)? else { return Ok(true) };
        let (mut keys, mut values) = (0, 0);
        unsafe {
            RegQueryInfoKeyW(key.0, None, None, None, Some(&mut keys), None, None, Some(&mut values), None, None, None, None)
                .ok()?;
            if keys != 0 || values != 0 {
                return Ok(false);
            }
            drop(key);
            RegDeleteKeyTransactedW(self.root, &HSTRING::from(path), 0, None, self.handle, None).ok()?;
        }
        Ok(true)
    }
}
