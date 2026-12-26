//! Only the browser that comes back to this exact loopback address with our nonce can finish sign-in.
use crate::api::scopes;
use crate::http::{Options, form};
use crate::{Answer, KAKAO_RETURN, Keys, Service, Trouble};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
use std::time::{Duration, Instant};
use windows::Win32::Security::Cryptography::*;
use windows::core::PSTR;

const LIMIT: usize = 16 * 1024;

pub struct Asking {
    listeners: Vec<TcpListener>,
    waiting: Vec<Connection>,
    until: Instant,
    state: String,
    link: String,
    pub redirect: String,
    pub verifier: Option<String>,
}

struct Connection {
    stream: TcpStream,
    data: Vec<u8>,
    until: Instant,
}

impl Asking {
    pub fn new(service: Service, keys: &Keys) -> Answer<Self> {
        let kakao = service == Service::Kakao;
        let port = if kakao { 47632 } else { 0 };
        let v4 = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|_| Trouble::Busy)?;
        let port = v4.local_addr().map_err(|_| Trouble::Other)?.port();
        let mut listeners = vec![v4];
        let redirect = if kakao {
            listeners.push(TcpListener::bind((Ipv6Addr::LOCALHOST, port)).map_err(|_| Trouble::Busy)?);
            KAKAO_RETURN.to_owned()
        } else {
            format!("http://127.0.0.1:{port}")
        };
        for listener in &listeners {
            listener.set_nonblocking(true).map_err(|_| Trouble::Other)?;
        }
        let state = nonce()?;
        let endpoint =
            if kakao { "https://kauth.kakao.com/oauth/authorize" } else { "https://accounts.google.com/o/oauth2/v2/auth" };
        let mut args = vec![
            ("client_id", keys.id.as_str()),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", scopes(service)),
            ("state", &state),
        ];
        let hash;
        let verifier = if kakao {
            None
        } else {
            let verifier = nonce()?;
            hash = challenge(&verifier)?;
            args.extend([("code_challenge_method", "S256"), ("code_challenge", hash.as_str())]);
            Some(verifier)
        };
        let link = format!("{endpoint}?{}", form(&args));
        Ok(Self {
            listeners,
            waiting: Vec::new(),
            until: Instant::now() + Duration::from_secs(600),
            state,
            link,
            redirect,
            verifier,
        })
    }

    #[cfg(not(test))]
    pub fn open(&self, _: &Options) -> Answer<()> {
        use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        use windows::core::{HSTRING, w};
        let address = HSTRING::from(self.link.as_str());
        let result = unsafe { ShellExecuteW(None, w!("open"), &address, None, None, SW_SHOWNORMAL) };
        if result.0 as usize > 32 { Ok(()) } else { Err(Trouble::Other) }
    }

    #[cfg(test)]
    pub fn open(&self, options: &Options) -> Answer<()> {
        options.opened.as_ref().ok_or(Trouble::Other)?.send(self.link.clone()).map_err(|_| Trouble::Other)
    }

    pub fn poll(&mut self) -> Option<Answer<String>> {
        let now = Instant::now();
        if now >= self.until {
            return Some(Err(Trouble::Refused));
        }
        for listener in &self.listeners {
            for _ in 0..4 {
                let Ok((stream, address)) = listener.accept() else { break };
                if address.ip().is_loopback() && self.waiting.len() < 12 && stream.set_nonblocking(true).is_ok() {
                    self.waiting.push(Connection { stream, data: Vec::new(), until: now + Duration::from_secs(3) });
                }
            }
        }
        let expected = self.redirect.strip_prefix("http://")?;
        let (host, path) = expected.split_once('/').unwrap_or((expected, ""));
        let mut answer = None;
        self.waiting.retain_mut(|connection| {
            if now >= connection.until || answer.is_some() {
                return false;
            }
            let mut buf = [0_u8; 4096];
            match connection.stream.read(&mut buf) {
                Err(e) => return e.kind() == ErrorKind::WouldBlock,
                Ok(0) => return false,
                Ok(n) => connection.data.extend_from_slice(&buf[..n]),
            }
            if connection.data.len() > LIMIT {
                return false;
            }
            if !connection.data.windows(4).any(|part| part == b"\r\n\r\n") {
                return true;
            }
            if let Some((code, korean)) = callback(&connection.data, host, path, &self.state) {
                let _ = connection.stream.write_all(page(korean, code.is_ok()).as_bytes());
                answer = Some(code);
            }
            false
        });
        answer
    }
}

fn callback(data: &[u8], host: &str, path: &str, state: &str) -> Option<(Answer<String>, bool)> {
    let text = std::str::from_utf8(data).ok()?.split_once("\r\n\r\n")?.0;
    let mut lines = text.split("\r\n");
    let mut request = lines.next()?.split_whitespace();
    if request.next()? != "GET" {
        return None;
    }
    let (route, query) = request.next()?.split_once('?')?;
    if route.strip_prefix('/')? != path || !matches!(request.next()?, "HTTP/1.1" | "HTTP/1.0") || request.next().is_some() {
        return None;
    }
    let (mut valid, mut korean) = (false, false);
    for line in lines {
        let (name, value) = line.split_once(':')?;
        if name.eq_ignore_ascii_case("Host") {
            if valid || !value.trim().eq_ignore_ascii_case(host) {
                return None;
            }
            valid = true;
        } else if name.eq_ignore_ascii_case("Accept-Language") {
            korean = value.trim().split(['-', ',', ';']).next()?.eq_ignore_ascii_case("ko");
        }
    }
    let (mut seen, mut answer) = (false, None);
    for part in query.split('&') {
        let (key, value) = part.split_once('=')?;
        match decode(key)?.as_str() {
            "state" if !seen && decode(value)? == state => seen = true,
            "code" if answer.is_none() && !value.is_empty() => answer = Some(Ok(decode(value)?)),
            "error" if answer.is_none() => {
                answer = Some(Err(match decode(value)?.as_str() {
                    "access_denied" => Trouble::Refused,
                    "invalid_client" | "redirect_uri_mismatch" => Trouble::WrongKeys,
                    _ => Trouble::NotAllowed,
                }))
            }
            "code" | "state" | "error" => return None,
            _ => {}
        }
    }
    (valid && seen).then_some((answer?, korean))
}

pub(crate) fn decode(value: &str) -> Option<String> {
    let mut bytes = value.bytes();
    let mut result = Vec::new();
    while let Some(c) = bytes.next() {
        result.push(match c {
            b'%' => {
                let high = (bytes.next()? as char).to_digit(16)?;
                let low = (bytes.next()? as char).to_digit(16)?;
                (16 * high + low) as u8
            }
            b'+' => b' ',
            _ => c,
        });
    }
    String::from_utf8(result).ok()
}

fn page(korean: bool, received: bool) -> String {
    let lang = if korean { "ko" } else { "en" };
    let message = match (korean, received) {
        (true, true) => "이 창을 닫고 Tsuta에서 연결을 확인하세요.",
        (false, true) => "Close this tab and check the connection in Tsuta.",
        (true, false) => "캘린더 연결을 취소했습니다.",
        (false, false) => "Calendar sign-in was cancelled.",
    };
    let body = format!(
        "<!doctype html><html lang='{lang}'><meta charset=utf-8><meta name=color-scheme \
        content='light dark'><title>Tsuta</title><body style='display:grid;place-items:center;\
        height:90vh;font:1.1rem system-ui'>{message}</body></html>"
    );
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\n\
        Referrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\n\
        Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

fn nonce() -> Answer<String> {
    let mut bytes = [0_u8; 32];
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(|_| Trouble::Other)?;
    base64(&bytes)
}

fn challenge(verifier: &str) -> Answer<String> {
    let mut hash = [0_u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, verifier.as_bytes(), &mut hash) }.ok().map_err(|_| Trouble::Other)?;
    base64(&hash)
}

fn base64(input: &[u8; 32]) -> Answer<String> {
    let mut buf = [0_u8; 48];
    let mut len = buf.len() as u32;
    let flags = CRYPT_STRING(CRYPT_STRING_BASE64.0 | CRYPT_STRING_NOCRLF);
    unsafe { CryptBinaryToStringA(input, flags, Some(PSTR(buf.as_mut_ptr())), &mut len) }.ok().map_err(|_| Trouble::Other)?;
    let encoded = std::str::from_utf8(&buf[..len as usize]).map_err(|_| Trouble::Other)?;
    Ok(encoded.trim_end_matches(['=', '\0']).replace('+', "-").replace('/', "_"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s256_matches_the_example_in_rfc_7636() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert!(challenge(verifier).unwrap() == "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert!(nonce().unwrap().len() == 43);
    }

    #[test]
    fn only_one_right_state_on_the_right_host_and_path() {
        let ask = |query: &str, host: &str| {
            let data = format!("GET /kakao?{query} HTTP/1.1\r\nHost: {host}\r\nAccept-Language: en-US\r\n\r\n");
            callback(data.as_bytes(), "localhost:47632", "kakao", "ours")
        };
        let host = "localhost:47632";
        assert!(ask("state=ours&code=yes", "example.test").is_none());
        assert!(ask("state=ours&code=yes&state=theirs", host).is_none());
        assert!(ask("error=access_denied", host).is_none());
        assert!(ask("state=ours&error=access_denied&code=yes", host).is_none());
        assert!(matches!(ask("state=ours&error=access_denied", host), Some((Err(Trouble::Refused), false))));
        assert!(matches!(ask("state=ours&code=ab%2B",host), Some((Ok(value),false)) if value == "ab+"));
        assert!(page(false, true).contains("Close this tab"));
    }

    #[test]
    fn slow_connections_are_bounded_and_the_listener_expires() {
        let mut asking = Asking::new(Service::Google, &Keys::default()).unwrap();
        let address = asking.listeners[0].local_addr().unwrap();
        let mut oversized = TcpStream::connect(address).unwrap();
        oversized.write_all(&vec![b'x'; LIMIT + 1]).unwrap();
        for _ in 0..12 {
            assert!(asking.poll().is_none());
        }
        assert!(asking.waiting.is_empty());
        let _slow = TcpStream::connect(address).unwrap();
        assert!(asking.poll().is_none());
        assert_eq!(asking.waiting.len(), 1);
        asking.waiting[0].until = Instant::now();
        assert!(asking.poll().is_none() && asking.waiting.is_empty());
        asking.until = Instant::now();
        assert!(matches!(asking.poll(), Some(Err(Trouble::Refused))));
    }
}
