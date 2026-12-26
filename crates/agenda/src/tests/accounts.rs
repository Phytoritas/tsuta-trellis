use super::*;
use crate::api::{Api, scopes};
use crate::browser::Asking;
use crate::http::Request;
use std::time::Instant;

fn connected() -> Value {
    json!({ "access_token":"bearer", "refresh_token":"next-refresh", "expires_in":3600, "scope":scopes(GOOGLE) })
}

fn google_calendars() -> String {
    ok(json!({"items":[{"id":"person@example.test","summary":"Research","primary":true,"accessRole":"owner"}]}))
}

fn callback(link: &str, state: &str, route: &str) -> TcpStream {
    let query = link.split_once('?').unwrap().1;
    let redirect = argument(query, "redirect_uri");
    let host = redirect.strip_prefix("http://").unwrap().split('/').next().unwrap();
    let mut stream = TcpStream::connect(host).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
    write!(stream, "GET {route}?state={state}&code=a%2Bb HTTP/1.1\r\nHost: {host}\r\nAccept-Language: ko-KR,en\r\n\r\n").unwrap();
    stream
}

#[test]
fn browser_state_reopen_cancel_and_write_replies() {
    let folder = Folder::new();
    let mut changed = google_row();
    changed["summary"] = json!("Edited elsewhere");
    changed["etag"] = json!("\"2\"");
    let server = Server::new(vec![
        ok(connected()),
        google_calendars(),
        ok(json!({"items":[],"nextSyncToken":"s1"})),
        ok(google_row()),
        response(412, "{}"),
        ok(changed),
        response(204, ""),
        response(200, ""),
    ]);
    let (agenda, news, links) = server.start(&folder);
    for service in Service::ALL {
        assert_eq!(next(&news), News::Account(service, Account::default()));
    }
    agenda.set_keys(GOOGLE, Some(keys()));
    assert!(matches!(next(&news), News::Account(GOOGLE, Account { has_keys: true, .. })));
    agenda.connect(GOOGLE);
    assert!(matches!(next(&news), News::Account(GOOGLE, Account { status: Status::Asking, .. })));
    let first = links.recv_timeout(Duration::from_secs(3)).unwrap();
    agenda.connect(GOOGLE);
    assert!(first == links.recv_timeout(Duration::from_secs(3)).unwrap());
    agenda.cancel(GOOGLE);
    assert!(matches!(next(&news), News::Account(GOOGLE, Account { status: Status::Off, trouble: None, .. })));
    agenda.connect(GOOGLE);
    let _ = next(&news);
    let link = links.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(link != first && link.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
    let query = link.split_once('?').unwrap().1;
    assert!(argument(query, "code_challenge_method") == "S256" && argument(query, "code_challenge").len() == 43);
    assert!(!link.contains(&keys().secret));
    let state = argument(query, "state");
    let _wrong = callback(&link, "wrong", "/");
    let _path = callback(&link, &state, "/elsewhere");
    let mut good = callback(&link, &state, "/");
    let mut page = String::new();
    good.read_to_string(&mut page).unwrap();
    assert!(page.contains("이 창") && page.contains("light dark") && !page.contains(&state));
    let request = server.request();
    assert!(request.starts_with("POST /token ") && request.contains("code=a%2Bb") && request.contains("code_verifier="));
    assert!(request.contains("client_secret="));
    assert!(matches!(next(&news), News::Account(GOOGLE, Account { status: Status::On { heard: None, .. }, .. })));
    assert!(matches!(next(&news), News::Account(GOOGLE, Account { status: Status::On { heard: Some(_), .. }, .. })));
    assert!(server.request().starts_with("GET /calendar/v3/users/me/calendarList"));
    assert!(server.request().starts_with("GET /calendar/v3/calendars/primary/events"));
    agenda.add(42, GOOGLE, "primary".to_owned(), draft());
    assert!(matches!(next(&news), News::Events(GOOGLE, items) if items.len() == 1));
    assert_eq!(next(&news), News::Added(42, Ok(id(GOOGLE))));
    let insert = server.request();
    assert!(insert.starts_with("POST /calendar/v3/calendars/primary/events ") && insert.contains("summary"));
    let mut new = draft();
    new.title = "Our change".to_owned();
    agenda.change(id(GOOGLE), new);
    assert!(matches!(next(&news), News::Account(GOOGLE, Account { trouble: Some(Trouble::Gone), .. })));
    assert!(matches!(next(&news), News::Events(GOOGLE, items) if items[0].title.as_deref() == Some("Edited elsewhere")));
    assert_eq!(next(&news), News::Changed(id(GOOGLE), Err(Trouble::Gone)));
    let patch = server.request();
    assert!(patch.contains("If-Match: \"1\"") && patch.ends_with(r#"{"summary":"Our change"}"#));
    assert!(server.request().starts_with("GET /calendar/v3/calendars/primary/events/one?"));
    agenda.remove(id(GOOGLE));
    assert!(matches!(next(&news), News::Account(GOOGLE, Account { trouble: None, .. })));
    assert!(matches!(next(&news), News::Events(GOOGLE, items) if items.is_empty()));
    assert_eq!(next(&news), News::Removed(id(GOOGLE), Ok(())));
    let delete = server.request();
    assert!(delete.starts_with("DELETE ") && delete.contains("If-Match: \"2\""));
    agenda.disconnect(GOOGLE);
    assert!(matches!(next(&news), News::Account(GOOGLE, Account { has_keys: true, status: Status::Off, .. })));
    assert!(server.request().starts_with("POST /revoke "));
}

#[test]
fn token_scopes_and_refresh_rotation() {
    let server = Server::new(vec![
        ok(json!({"scope":"https://www.googleapis.com/auth/calendar.events"})),
        response(401, "{}"),
        ok(json!({"access_token":"renewed","expires_in":3600})),
        ok(json!({"ok":true})),
        response(401, "{}"),
        ok(json!({"access_token":"renewed","expires_in":3600,"refresh_token":"rotated"})),
        ok(json!({})),
        response(403, r#"{"code":-402}"#),
    ]);
    let mut http = server.http();
    let keys = keys();
    let asking = Asking::new(GOOGLE, &keys).unwrap();
    assert!(matches!(api::login(&mut http, GOOGLE, &keys, &asking, "code"), Err(Trouble::Refused)));
    let mut tokens = saved().login.unwrap().tokens;
    let mut api = Api { http: &mut http, service: KAKAO, keys: &keys, tokens: &mut tokens };
    assert!(api.request(Request::get("/calendar")).is_ok());
    assert!(api.tokens.refresh == "refresh-value");
    assert!(api.request(Request::get("/calendar")).is_ok());
    assert!(api.tokens.refresh == "rotated");
    assert!(matches!(api.request(Request::get("/calendar")), Err(Trouble::SignedOut)));
    let _exchange = server.request();
    assert!(server.request().contains("Bearer access-value"));
    let refresh = server.request();
    assert!(refresh.starts_with("POST /oauth/token ") && refresh.contains("grant_type=refresh_token"));
    assert!(server.request().contains("Bearer renewed"));
}

#[test]
fn encrypted_restart_expired_permission_and_key_removal() {
    let folder = Folder::new();
    let mut saved = [saved(), Saved::default()];
    saved[0].login.as_mut().unwrap().books.push(daybook());
    store::write(&folder.0, &saved).unwrap();
    let encrypted = std::fs::read(folder.0.join("agenda.dat")).unwrap();
    for value in [keys().secret, "access-value".to_owned(), "refresh-value".to_owned(), draft().title] {
        assert!(!encrypted.windows(value.len()).any(|w| w == value.as_bytes()));
    }
    let temp = folder.0.join("agenda.dat.new");
    std::fs::create_dir(&temp).unwrap();
    assert!(store::write(&folder.0, &saved).is_err());
    assert!(std::fs::read(folder.0.join("agenda.dat")).unwrap() == encrypted);
    std::fs::remove_dir(temp).unwrap();
    let server = Server::new(vec![response(401, "{}"), response(400, r#"{"error":"invalid_grant"}"#)]);
    let (agenda, news, _) = server.start(&folder);
    assert!(matches!(next(&news), News::Account(GOOGLE, Account { status: Status::On { .. }, .. })));
    assert!(matches!(next(&news), News::Events(GOOGLE, items) if items[0].title.as_deref() == Some(draft().title.as_str())));
    let _kakao = next(&news);
    assert!(matches!(
        next(&news),
        News::Account(GOOGLE, Account { status: Status::Off, has_keys: true, trouble: Some(Trouble::SignedOut) })
    ));
    assert!(matches!(next(&news), News::Events(GOOGLE, items) if items.is_empty()));
    let kept = store::read(&folder.0).unwrap();
    assert!(kept[0].login.is_none() && kept[0].keys == Some(keys()));
    agenda.set_keys(GOOGLE, None);
    assert_eq!(next(&news), News::Account(GOOGLE, Account::default()));
    assert!(!folder.0.join("agenda.dat").exists());
}

#[test]
fn malformed_replies_redirects_errors_and_interrupted_body() {
    let server = Server::new(vec![
        response(200, "{broken"),
        response(403, "{}"),
        response(429, "{}"),
        response(403, r#"{"error":{"errors":[{"reason":"rateLimitExceeded"}]}}"#),
        "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/elsewhere\r\nContent-Length: 0\r\n\r\n".to_owned(),
        "HTTP/1.1 200 OK\r\nContent-Length: 55\r\nConnection: close\r\n\r\n{}".to_owned(),
    ]);
    let mut http = server.http();
    let keys = keys();
    let mut tokens = saved().login.unwrap().tokens;
    let mut api = Api { http: &mut http, service: GOOGLE, keys: &keys, tokens: &mut tokens };
    for expected in [Trouble::Other, Trouble::NotAllowed, Trouble::Busy, Trouble::Busy, Trouble::Other, Trouble::Offline] {
        assert_eq!(api.request(Request::get("/events")).err(), Some(expected));
    }
}

#[test]
fn slow_server_never_holds_the_window_open() {
    let folder = Folder::new();
    store::write(&folder.0, &[saved(), Saved::default()]).unwrap();
    let server = Server::new(vec!["pause".to_owned()]);
    let (agenda, news, _) = server.start(&folder);
    let _request = server.request();
    let file = folder.0.join("agenda.dat");
    let previous = std::fs::read(&file).unwrap();
    let begin = Instant::now();
    drop(agenda);
    assert!(begin.elapsed() < Duration::from_millis(500));
    drop(server);
    while news.recv_timeout(Duration::from_secs(5)).is_ok() {}
    assert!(news.try_recv() == Err(mpsc::TryRecvError::Disconnected));
    assert!(std::fs::read(file).unwrap() == previous);
}

#[test]
fn private_values_stay_out_of_debug() {
    let mut login = saved().login.unwrap();
    login.books.push(daybook());
    let news = News::Events(GOOGLE, login.events(GOOGLE).into());
    let shown = format!("{news:?} {:?} {:?}", draft(), daybook().calendar);
    assert!(!shown.contains(&draft().title) && !shown.contains(&draft().memo) && !shown.contains("Research"));
}

#[test]
fn kakao_dual_loopback_sign_in_refresh_and_unlink() {
    let keys = keys();
    let mut asking = Asking::new(KAKAO, &keys).unwrap();
    let (open, browser) = mpsc::channel();
    let mut options = Options { port: None, opened: Some(open) };
    asking.open(&options).unwrap();
    let link = browser.recv().unwrap();
    assert!(link.starts_with("https://kauth.kakao.com/oauth/authorize?") && !link.contains(&keys.secret));
    let query = link.split_once('?').unwrap().1;
    assert!(argument(query, "redirect_uri") == KAKAO_RETURN && argument(query, "scope") == "talk_calendar");
    let state = argument(query, "state");
    let mut v4 = TcpStream::connect(("127.0.0.1", 47632)).unwrap();
    let mut v6 = TcpStream::connect(("::1", 47632)).unwrap();
    write!(v4, "GET /kakao?state=bad&code=a HTTP/1.1\r\nHost: localhost:47632\r\n\r\n").unwrap();
    write!(v6, "GET /kakao?state={state}&code=abc HTTP/1.1\r\nHost: localhost:47632\r\n\r\n").unwrap();
    let code = (0..50)
        .find_map(|_| {
            std::thread::sleep(Duration::from_millis(5));
            asking.poll()
        })
        .unwrap()
        .unwrap();
    assert!(code == "abc");
    let server = Server::new(vec![
        ok(json!({"access_token":"test","refresh_token":"renew","expires_in":30,"scope":"talk_calendar"})),
        ok(json!({"access_token":"new","expires_in":3600})),
        ok(json!({"id":42})),
    ]);
    options.port = Some(server.port);
    let mut http = Http::new(options, Arc::new(AtomicBool::new(false)));
    let login = api::login(&mut http, KAKAO, &keys, &asking, &code).unwrap();
    let mut original = Saved { keys: Some(keys), login: Some(login) };
    sync::revoke(&mut http, KAKAO, &mut original).unwrap();
    let exchange = server.request();
    assert!(exchange.starts_with("POST /oauth/token ") && exchange.contains("client_secret="));
    assert!(!exchange.contains("code_verifier") && exchange.contains("redirect_uri="));
    assert!(server.request().contains("grant_type=refresh_token"));
    let unlink = server.request();
    assert!(unlink.starts_with("POST /v1/user/unlink ") && unlink.contains("Bearer new"));
}

#[test]
fn failed_change_restores_the_snapshot_without_losing_the_login() {
    let folder = Folder::new();
    let mut saved = [saved(), Saved::default()];
    saved[0].login.as_mut().unwrap().books.push(daybook());
    store::write(&folder.0, &saved).unwrap();
    let server =
        Server::new(vec![google_calendars(), ok(json!({"items":[google_row()],"nextSyncToken":"s1"})), response(403, "{}")]);
    let (agenda, news, _) = server.start(&folder);
    for _ in 0..3 {
        let _ = next(&news);
    }
    assert!(matches!(next(&news), News::Account(GOOGLE, Account { status: Status::On { heard: Some(_), .. }, .. })));
    agenda.change(id(GOOGLE), Draft { memo: "replacement".to_owned(), ..draft() });
    assert!(matches!(next(&news), News::Account(GOOGLE, Account { trouble: Some(Trouble::NotAllowed), .. })));
    assert!(matches!(next(&news),News::Events(GOOGLE,items) if items[0].memo == draft().memo));
    assert_eq!(next(&news), News::Changed(id(GOOGLE), Err(Trouble::NotAllowed)));
    agenda.show_calendar(GOOGLE, "primary".to_owned(), false);
    assert!(matches!(next(&news), News::Account(GOOGLE, Account { status: Status::On { .. }, .. })));
    assert!(matches!(next(&news),News::Events(GOOGLE,items) if items.is_empty()));
    assert!(!store::read(&folder.0).unwrap()[0].login.as_ref().unwrap().books[0].calendar.shown);
}

#[test]
fn wrong_client_and_lost_scope_are_different_failures() {
    let server = Server::new(vec![
        response(401, r#"{"error":"invalid_client"}"#),
        ok(json!({"scope":"https://www.googleapis.com/auth/calendar.events","access_token":"partial","expires_in":3600})),
    ]);
    let mut http = server.http();
    let keys = keys();
    let asking = Asking::new(GOOGLE, &keys).unwrap();
    assert!(matches!(api::login(&mut http, GOOGLE, &keys, &asking, "code"), Err(Trouble::WrongKeys)));
    let mut tokens = saved().login.unwrap().tokens;
    tokens.until = now();
    let mut api = Api { http: &mut http, service: GOOGLE, keys: &keys, tokens: &mut tokens };
    assert_eq!(api.request(Request::get("/events")).err(), Some(Trouble::SignedOut));
}

#[test]
fn a_broken_file_does_not_become_an_empty_login() {
    let folder = Folder::new();
    let target = folder.0.join("agenda.dat");
    std::fs::write(&target, b"not protected").unwrap();
    let server = Server::new(vec![]);
    let (_agenda, news, _) = server.start(&folder);
    for service in Service::ALL {
        assert!(matches!(next(&news),News::Account(s,Account {trouble:Some(Trouble::Other),..}) if s==service));
    }
    assert!(std::fs::read(&target).unwrap() == b"not protected");
    assert!(server.requests.try_recv().is_err());
}
