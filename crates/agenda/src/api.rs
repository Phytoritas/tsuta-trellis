//! When a request meets an expired bearer token, renew it and try the request once.
use crate::browser::Asking;
use crate::clock::now;
use crate::http::{Host, Http, Request, Response, form};
use crate::store::{Login, Tokens};
use crate::{Answer, Keys, Service, Trouble};
use serde_json::Value;

pub fn scopes(service: Service) -> &'static str {
    match service {
        Service::Google => {
            "https://www.googleapis.com/auth/calendar.events \
            https://www.googleapis.com/auth/calendar.calendarlist.readonly"
        }
        Service::Kakao => "talk_calendar",
    }
}

pub fn field<'a>(value: &'a Value, name: &str) -> Answer<&'a str> {
    value[name].as_str().filter(|s| !s.is_empty()).ok_or(Trouble::Other)
}

pub fn list<'a>(value: &'a Value, name: &str) -> Answer<&'a [Value]> {
    value[name].as_array().map(Vec::as_slice).ok_or(Trouble::Other)
}

pub fn colour(hex: &str) -> Option<[u8; 3]> {
    let number = (hex.len() == 6).then(|| u32::from_str_radix(hex, 16).ok()).flatten()?;
    Some([(number >> 16) as u8, (number >> 8) as u8, number as u8])
}

pub fn login(http: &mut Http, service: Service, keys: &Keys, asking: &Asking, code: &str) -> Answer<Login> {
    let mut args = vec![("code", code), ("redirect_uri", &asking.redirect), ("grant_type", "authorization_code")];
    if let Some(ref verifier) = asking.verifier {
        args.push(("code_verifier", verifier));
    }
    let tokens = token(http, service, keys, args, None)?;
    Ok(Login { tokens, account: String::new(), books: Vec::new(), heard: None })
}

fn token<'a>(
    http: &mut Http,
    service: Service,
    keys: &'a Keys,
    mut args: Vec<(&'a str, &'a str)>,
    original: Option<&str>,
) -> Answer<Tokens> {
    args.push(("client_id", &keys.id));
    if !keys.secret.is_empty() {
        args.push(("client_secret", &keys.secret));
    }
    let (host, path) = match service {
        Service::Google => (Host::GoogleAuth, "/token"),
        Service::Kakao => (Host::KakaoAuth, "/oauth/token"),
    };
    let response = http.send(host, &Request::post(path, &form(&args)), None)?;
    if !(200..300).contains(&response.code) {
        let reason = response.value["error"].as_str().unwrap_or_default();
        let code = response.value["error_code"].as_str().unwrap_or_default();
        return Err(match (reason, code) {
            (_, "KOE237") => Trouble::Busy,
            ("invalid_client" | "unauthorized_client" | "redirect_uri_mismatch", _) | (_, "KOE303") => Trouble::WrongKeys,
            ("access_denied", _) | ("invalid_grant", _) if original.is_none() => Trouble::Refused,
            ("invalid_grant" | "access_denied", _) | (_, "KOE322") => Trouble::SignedOut,
            _ => problem(&response),
        });
    }
    let value = response.value;
    // Kakao can omit scope on refresh. Google tells us exactly which boxes the user ticked.
    if let Some(granted) = value["scope"].as_str() {
        if !scopes(service).split_ascii_whitespace().all(|required| granted.split_ascii_whitespace().any(|s| s == required)) {
            return Err(if original.is_some() { Trouble::SignedOut } else { Trouble::Refused });
        }
    } else if service == Service::Google && original.is_none() {
        return Err(Trouble::Refused);
    }
    let access = field(&value, "access_token")?.to_owned();
    let refresh = value["refresh_token"].as_str().filter(|s| !s.is_empty()).or(original).ok_or(Trouble::Other)?.to_owned();
    let lifetime = value["expires_in"].as_i64().filter(|&s| s > 0).ok_or(Trouble::Other)?;
    Ok(Tokens { access, refresh, until: now().saturating_add(lifetime) })
}

pub struct Api<'a> {
    pub service: Service,
    pub http: &'a mut Http,
    pub keys: &'a Keys,
    pub tokens: &'a mut Tokens,
}

impl Api<'_> {
    fn refresh(&mut self) -> Answer<()> {
        let args = vec![("grant_type", "refresh_token"), ("refresh_token", self.tokens.refresh.as_str())];
        *self.tokens = token(self.http, self.service, self.keys, args, Some(&self.tokens.refresh))?;
        Ok(())
    }

    pub fn request(&mut self, request: Request) -> Answer<Value> {
        let mut refreshed = false;
        if self.tokens.until <= now() + 60 {
            self.refresh()?;
            refreshed = true;
        }
        loop {
            let host = match self.service {
                Service::Google => Host::Google,
                Service::Kakao => Host::Kakao,
            };
            let response = self.http.send(host, &request, Some(&self.tokens.access))?;
            if response.code == 401 && !refreshed {
                self.refresh()?;
                refreshed = true;
            } else if (200..300).contains(&response.code) {
                return Ok(response.value);
            } else {
                return Err(problem(&response));
            }
        }
    }

    pub fn revoke(&mut self) -> Answer<()> {
        match self.service {
            Service::Google => {
                let body = form(&[("token", &self.tokens.refresh)]);
                let response = self.http.send(Host::GoogleAuth, &Request::post("/revoke", &body), None)?;
                if !(200..300).contains(&response.code) {
                    return Err(problem(&response));
                }
            }
            Service::Kakao => {
                self.request(Request::post("/v1/user/unlink", ""))?;
            }
        }
        Ok(())
    }
}

fn problem(response: &Response) -> Trouble {
    let value = &response.value;
    let reason = value["error"]["errors"][0]["reason"].as_str().unwrap_or_default();
    match (response.code, value["code"].as_i64(), reason) {
        (401, _, _) | (_, Some(-402), _) | (403, _, "insufficientPermissions") => Trouble::SignedOut,
        (429, _, _) | (403, _, "rateLimitExceeded" | "userRateLimitExceeded" | "quotaExceeded") => Trouble::Busy,
        (403, _, _) | (_, Some(-501), _) => Trouble::NotAllowed,
        (404 | 410 | 412, _, _) | (_, Some(-520), _) => Trouble::Gone,
        (500..=599, _, _) => Trouble::Offline,
        _ => Trouble::Other,
    }
}
