//! HTTP stays on the calendar thread. Production destinations are fixed and HTTPS only.
use crate::{Answer, Trouble};
use serde_json::Value;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use windows::Win32::Networking::WinHttp::*;
use windows::core::{HSTRING, PCWSTR, w};

#[derive(Default)]
pub struct Options {
    #[cfg(test)]
    pub port: Option<u16>,
    #[cfg(test)]
    pub opened: Option<std::sync::mpsc::Sender<String>>,
}

pub struct Http {
    pub options: Options,
    pub stop: Arc<AtomicBool>,
    session: Option<Handle>,
}

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Answer<Self> {
        if handle.is_null() { Err(Trouble::Offline) } else { Ok(Self(handle)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

pub enum Host {
    Google,
    GoogleAuth,
    Kakao,
    KakaoAuth,
}

impl Host {
    fn name(&self) -> PCWSTR {
        match self {
            Self::Google => w!("www.googleapis.com"),
            Self::GoogleAuth => w!("oauth2.googleapis.com"),
            Self::Kakao => w!("kapi.kakao.com"),
            Self::KakaoAuth => w!("kauth.kakao.com"),
        }
    }
}

pub struct Request<'a> {
    pub method: &'static str,
    pub path: &'a str,
    pub body: &'a str,
    pub etag: Option<&'a str>,
}

impl<'a> Request<'a> {
    pub fn get(path: &'a str) -> Self {
        Self { method: "GET", path, body: "", etag: None }
    }

    pub fn post(path: &'a str, body: &'a str) -> Self {
        Self { method: "POST", path, body, etag: None }
    }
}

pub struct Response {
    pub code: u32,
    pub value: Value,
}

impl Http {
    pub fn new(options: Options, stop: Arc<AtomicBool>) -> Self {
        Self { options, stop, session: None }
    }

    fn session(&mut self) -> Answer<&Handle> {
        if let Some(ref session) = self.session {
            return Ok(session);
        }
        let none = PCWSTR::null();
        let proxy = if cfg!(test) { WINHTTP_ACCESS_TYPE_NO_PROXY } else { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY };
        let made = unsafe {
            let handle = Handle::new(WinHttpOpen(w!("TsutaWin/0.2"), proxy, none, none, 0))?;
            WinHttpSetTimeouts(handle.0, 5000, 5000, 5000, 5000).map_err(|_| Trouble::Offline)?;
            handle
        };
        Ok(self.session.insert(made))
    }

    pub fn send(&mut self, host: Host, request: &Request, bearer: Option<&str>) -> Answer<Response> {
        if self.stop.load(Ordering::Acquire) {
            return Err(Trouble::Offline);
        }
        let start = Instant::now();
        let mut headers = String::from("Accept: application/json\r\n");
        if !request.body.is_empty() || request.method == "POST" {
            if matches!(host, Host::Google) {
                headers.push_str("Content-Type: application/json; charset=utf-8\r\n");
            } else {
                headers.push_str("Content-Type: application/x-www-form-urlencoded; charset=utf-8\r\n");
            }
        }
        for (prefix, value) in [("Authorization: Bearer ", bearer), ("If-Match: ", request.etag)] {
            if let Some(value) = value {
                if value.is_empty() || !value.bytes().all(|c| c.is_ascii_graphic()) {
                    return Err(Trouble::Other);
                }
                headers.push_str(prefix);
                headers.push_str(value);
                headers.push_str("\r\n");
            }
        }
        let headers: Vec<_> = headers.encode_utf16().collect();
        let path = HSTRING::from(request.path);
        let method = HSTRING::from(request.method);
        let size = u32::try_from(request.body.len()).map_err(|_| Trouble::Other)?;
        let payload = (size > 0).then(|| request.body.as_ptr().cast());
        let (name, port, flags) = (host.name(), INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_FLAG_SECURE);
        #[cfg(test)]
        let (name, port, flags) = {
            let _ = (name, port, flags);
            (w!("127.0.0.1"), self.options.port.ok_or(Trouble::Offline)?, WINHTTP_OPEN_REQUEST_FLAGS(0))
        };
        let none = PCWSTR::null();
        let server = Handle::new(unsafe { WinHttpConnect(self.session()?.0, name, port, 0) })?;
        let handle = unsafe {
            let call = Handle::new(WinHttpOpenRequest(server.0, &method, &path, none, none, null(), flags))?;
            let disabled = (WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES).to_ne_bytes();
            WinHttpSetOption(Some(call.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&disabled)).map_err(|_| Trouble::Other)?;
            WinHttpSendRequest(call.0, Some(&headers), payload, size, size, 0)
                .and_then(|()| WinHttpReceiveResponse(call.0, null_mut()))
                .map_err(|_| Trouble::Offline)?;
            call
        };
        let code = number(&handle, WINHTTP_QUERY_STATUS_CODE).ok_or(Trouble::Offline)?;
        let expected = number(&handle, WINHTTP_QUERY_CONTENT_LENGTH);
        let mut bytes = Vec::new();
        let mut piece = [0_u8; 8192];
        loop {
            if self.stop.load(Ordering::Acquire) || start.elapsed() > Duration::from_secs(30) {
                return Err(Trouble::Offline);
            }
            let mut read = 0;
            unsafe { WinHttpReadData(handle.0, piece.as_mut_ptr().cast(), piece.len() as u32, &mut read) }
                .map_err(|_| Trouble::Offline)?;
            if read == 0 {
                break;
            }
            if bytes.len() + read as usize > 16 * 1024 * 1024 {
                return Err(Trouble::Other);
            }
            bytes.extend_from_slice(&piece[..read as usize]);
        }
        if expected.is_some_and(|len| len as usize != bytes.len()) {
            return Err(Trouble::Offline);
        }
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            match serde_json::from_slice(&bytes) {
                Ok(value) => value,
                Err(_) if !(200..300).contains(&code) => Value::Null,
                Err(_) => return Err(Trouble::Other),
            }
        };
        Ok(Response { code, value })
    }
}

fn number(handle: &Handle, key: u32) -> Option<u32> {
    let mut value = 0_u32;
    let mut size = u32::BITS / 8;
    unsafe {
        WinHttpQueryHeaders(
            handle.0,
            key | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut value).cast()),
            &mut size,
            null_mut(),
        )
        .ok()?;
    }
    Some(value)
}

pub fn encode(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::new();
    for c in text.bytes() {
        if c.is_ascii_alphanumeric() || b"-_.~".contains(&c) {
            out.push(c as char);
        } else {
            out.push('%');
            out.push(HEX[(c / 16) as usize] as char);
            out.push(HEX[(c % 16) as usize] as char);
        }
    }
    out
}

pub fn form(parts: &[(&str, &str)]) -> String {
    parts.iter().map(|(key, value)| format!("{key}={}", encode(value))).collect::<Vec<_>>().join("&")
}
