use super::*;
use crate::api::Api;

fn calendars() -> String {
    ok(
        json!({"items":[{"id":"me@example.test","summary":"Personal","primary":true,"accessRole":"owner","backgroundColor":"#0149aA"}]}),
    )
}

#[test]
fn google_initial_delta_pages_invalidated_token_and_decline() {
    let mut declined = google_row();
    declined["id"] = json!("ignored");
    declined["attendees"] = json!([{"self":true,"responseStatus":"declined"}]);
    let mut changed = google_row();
    changed["id"] = json!("second");
    let server = Server::new(vec![
        calendars(),
        ok(json!({"items":[google_row()],"nextPageToken":"p+"})),
        ok(json!({"items":[declined],"nextSyncToken":"s1"})),
        calendars(),
        ok(json!({"items":[{"id":"one","status":"cancelled"}],"nextPageToken":"b"})),
        ok(json!({"items":[changed],"nextSyncToken":"s2"})),
        calendars(),
        response(410, "{}"),
        ok(json!({"items":[google_row()],"nextSyncToken":"s3"})),
        calendars(),
        ok(json!({"items":[{"id":"one","status":"cancelled"}],"nextPageToken":"oops"})),
        response(200, "{"),
    ]);
    let mut state = saved();
    let mut http = server.http();
    let windows = Window::months(today(), None);
    sync::read(&mut http, &mut state, GOOGLE, &windows, true).unwrap();
    let login = state.login.as_ref().unwrap();
    assert!(login.account == "me@example.test" && login.books[0].calendar.colour == Some([1, 73, 170]));
    let items = login.events(GOOGLE);
    assert!(items.len() == 1 && items[0].repeats && items[0].editable && items[0].id == id(GOOGLE));
    assert!(server.request().starts_with("GET /calendar/v3/users/me/calendarList"));
    let full = server.request();
    assert!(full.contains("singleEvents=true") && full.contains("timeMin=") && full.contains("timeMax="));
    assert!(server.request().contains("pageToken=p%2B"));
    sync::read(&mut http, &mut state, GOOGLE, &windows, false).unwrap();
    assert!(state.login.as_ref().unwrap().events(GOOGLE)[0].id.id == "second");
    let _ = server.request();
    for _ in 0..2 {
        let delta = server.request();
        assert!(delta.contains("syncToken=s1") && !delta.contains("timeMin") && !delta.contains("timeMax"));
    }
    sync::read(&mut http, &mut state, GOOGLE, &windows, false).unwrap();
    let _ = server.request();
    assert!(server.request().contains("syncToken=s2"));
    let full = server.request();
    assert!(!full.contains("syncToken") && full.contains("timeMin"));
    assert_eq!(state.login.as_ref().unwrap().events(GOOGLE), items);
    assert!(sync::read(&mut http, &mut state, GOOGLE, &windows, false).is_err());
    assert_eq!(state.login.as_ref().unwrap().events(GOOGLE), items);
}

#[test]
fn kakao_busy_entries_pagination_and_calendar_switches() {
    let mut state = saved();
    let mut window = Window::months(today(), None)[0];
    window.until = window.first + 95;
    let span = Span::written(draft().time).unwrap();
    let busy = json!({"time":{"start_at":clock::iso(span.start,false),"end_at":clock::iso(span.end,false),"all_day":true}});
    let after = "https://kapi.kakao.com/v2/api/calendar/events?calendar_id=primary&next_page_token=t%2B";
    let mut replies = vec![
        ok(json!({"calendars":[{"id":"primary"},{"id":"user-x"},{"id":"user-y","name":"Lab","color":"MINT"}]})),
        ok(json!({"id":123})),
        ok(json!({"events":[busy],"has_next":true,"after_url":after})),
        ok(json!({"events":[busy],"has_next":false})),
        ok(json!({"events":[busy],"has_next":false})),
    ];
    replies.extend((0..10).map(|_| ok(json!({"events":[],"has_next":false}))));
    let server = Server::new(replies);
    sync::read(&mut server.http(), &mut state, KAKAO, &[window], true).unwrap();
    let login = state.login.as_ref().unwrap();
    let events = login.events(KAKAO);
    assert!(events.len() == 2 && events[0].id != events[1].id);
    assert!(events.iter().all(|event| event.title.is_none() && !event.editable && event.time == draft().time));
    assert!(login.books[0].calendar.writable && !login.books[1].calendar.writable && login.books[2].calendar.writable);
    assert_eq!(login.books[2].calendar.colour, Some([92, 197, 190]));
    let _ = (server.request(), server.request());
    let call = server.request();
    assert!(call.contains("calendar_id=primary") && call.contains("limit=1000"));
    assert!(server.request().contains("next_page_token=t%2B"));
    for _ in 0..3 {
        assert!(server.request().contains("calendar_id=primary"));
    }
    assert!(server.request().contains("calendar_id=user-x"));
}

#[test]
fn after_url_cannot_change_host() {
    let mut book = daybook();
    let server = Server::new(vec![ok(json!({
        "events":[],"has_next":true,"after_url":"https://kapi.kakao.com.invalid/v2/api/calendar/events?next_page_token=a"
    }))]);
    let mut http = server.http();
    let keys = keys();
    let mut tokens = saved().login.unwrap().tokens;
    let mut api = Api { http: &mut http, service: KAKAO, keys: &keys, tokens: &mut tokens };
    assert!(kakao::load(&mut api, &mut book, None, &Window::months(today(), None), true).is_err());
    assert!(server.request().starts_with("GET /v2/api/calendar/events"));
    assert!(server.requests.try_recv().is_err());
}

fn detail(id: &str, memo: &str) -> String {
    let span = Span::written(draft().time).unwrap();
    ok(json!({"event":{
        "id":id,"type":"USER","calendar_id":"primary","is_recur_event":true,"is_host":true,
        "title":draft().title, "description":memo,
        "time":{"start_at":clock::iso(span.start,false),"end_at":clock::iso(span.end,false),"all_day":true}
    }}))
}

#[test]
fn kakao_write_only_this_occurrence_and_keep_a_concurrent_change() {
    let mut saved = saved();
    let mut book = daybook();
    book.events.clear();
    saved.login.as_mut().unwrap().books.push(book);
    let occurrence = "one_20260520T120000Z";
    let key = EventId { id: occurrence.to_owned(), ..id(KAKAO) };
    let server = Server::new(vec![
        ok(json!({"event_id":"one"})),
        detail(occurrence, &draft().memo),
        response(200, ""),
        detail(occurrence, "someone else"),
        detail(occurrence, "someone else"),
        response(200, ""),
    ]);
    let mut http = server.http();
    let created = sync::add(&mut http, &mut saved, KAKAO, "primary".to_owned(), &draft()).unwrap();
    assert_eq!(created, id(KAKAO));
    let post = server.request();
    let args = post.split_once("\r\n\r\n").unwrap().1;
    let event: Value = serde_json::from_str(&argument(args, "event")).unwrap();
    assert!(post.starts_with("POST /v2/api/calendar/create/event ") && argument(args, "calendar_id") == "primary");
    assert!(event["time"]["start_at"].as_str().unwrap().ends_with("T00:00:00Z") && event["time"]["all_day"] == true);
    let entries = &mut saved.login.as_mut().unwrap().books[0].events;
    let mut one = entries.remove("one").unwrap();
    one.repeats = true;
    entries.insert(occurrence.to_owned(), one);
    let changed = Draft { memo: String::new(), ..draft() };
    sync::edit(&mut http, &mut saved, &key, Some(&changed)).unwrap();
    assert!(server.request().starts_with("GET /v2/api/calendar/event?event_id=one_"));
    let update = server.request();
    assert!(update.starts_with("POST /v2/api/calendar/update/event/host ") && update.contains("recur_update_type=THIS"));
    assert!(argument(update.split_once("\r\n\r\n").unwrap().1, "event") == r#"{"description":null}"#);
    assert_eq!(sync::edit(&mut http, &mut saved, &key, None), Err(Trouble::Gone));
    assert!(saved.login.as_ref().unwrap().events(KAKAO)[0].memo == "someone else");
    assert!(server.request().starts_with("GET "));
    sync::edit(&mut http, &mut saved, &key, None).unwrap();
    assert!(server.request().starts_with("GET "));
    let delete = server.request();
    assert!(delete.starts_with("DELETE /v2/api/calendar/delete/event?") && delete.contains("recur_update_type=THIS"));
}

#[test]
fn invalid_kakao_times_and_lengths_never_reach_the_service() {
    let server = Server::new(vec![]);
    let mut http = server.http();
    let mut state = saved();
    state.login.as_mut().unwrap().books.push(daybook());
    let invalid = [
        Draft { title: "긴".repeat(51), ..draft() },
        Draft { memo: "a".repeat(5001), ..draft() },
        Draft { time: Time::Hours { date: today(), begin: 601, length: 15 }, ..draft() },
        Draft { time: Time::Days { first: Date::new(2051, 1, 1).unwrap(), count: 1 }, ..draft() },
    ];
    for item in invalid {
        assert!(sync::add(&mut http, &mut state, KAKAO, "primary".to_owned(), &item).is_err());
    }
    assert!(server.requests.try_recv().is_err());
}

#[test]
fn google_patch_keeps_untouched_fields_and_replaces_the_etag() {
    let mut saved = saved();
    saved.login.as_mut().unwrap().books.push(daybook());
    let mut changed = google_row();
    changed["description"] = json!("new");
    changed["etag"] = json!("\"2\"");
    let server = Server::new(vec![ok(changed), response(204, "")]);
    let mut http = server.http();
    let update = Draft { memo: "new".to_owned(), ..draft() };
    sync::edit(&mut http, &mut saved, &id(GOOGLE), Some(&update)).unwrap();
    let patch = server.request();
    assert!(patch.starts_with("PATCH /calendar/v3/calendars/primary/events/one "));
    assert!(patch.ends_with(r#"{"description":"new"}"#) && patch.contains("If-Match: \"1\""));
    let items = saved.login.as_ref().unwrap().events(GOOGLE);
    assert!(items[0].repeats && items[0].memo == "new" && items[0].time == draft().time);
    sync::edit(&mut http, &mut saved, &id(GOOGLE), None).unwrap();
    assert!(server.request().contains("If-Match: \"2\""));
}

#[test]
fn kakao_brief_needs_detail_for_the_description() {
    let occurrence = "one_20260520T120000Z";
    let span = Span::written(draft().time).unwrap();
    let brief = json!({
        "id":occurrence,"calendar_id":"primary","type":"USER","is_host":true,"is_recur_event":true,"title":draft().title,
        "time":{"start_at":clock::iso(span.start,false),"end_at":clock::iso(span.end,false),"all_day":true}
    });
    let page = || ok(json!({"events":[brief],"has_next":false}));
    let server = Server::new(vec![page(), detail(occurrence, "first"), page(), page(), detail(occurrence, "latest")]);
    let mut http = server.http();
    let keys = keys();
    let mut tokens = saved().login.unwrap().tokens;
    let mut api = Api { http: &mut http, service: KAKAO, keys: &keys, tokens: &mut tokens };
    let when = today().days();
    let window = Window { first: when, until: when + 2 };
    let mut previous = None;
    for (details, memo) in [(true, "first"), (false, "first"), (true, "latest")] {
        let mut book = daybook();
        book.events.clear();
        kakao::load(&mut api, &mut book, previous.as_ref(), &[window], details).unwrap();
        assert!(book.events[occurrence].memo == memo && book.events[occurrence].repeats);
        previous = Some(book);
    }
}
