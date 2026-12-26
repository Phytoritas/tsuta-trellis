//! Kakao gives only a time for events made elsewhere. Query by calendar so that even
//! those entries can follow the right visibility switch without guessing their origin.
use crate::api::{Api, colour, field, list};
use crate::clock::{DAY, Span, Window, iso};
use crate::http::{Request, encode, form};
use crate::store::{Book, Item};
use crate::{Answer, Calendar, Draft, Trouble};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

const EVENTS: &str = "/v2/api/calendar/events";

pub fn calendars(api: &mut Api, known: &str) -> Answer<(String, Vec<Calendar>)> {
    let value = api.request(Request::get("/v2/api/calendar/calendars"))?;
    let mut calendars = Vec::new();
    for key in ["calendars", "subscribe_calendars"] {
        if value.get(key).is_none() {
            continue;
        }
        for row in list(&value, key)? {
            let id = field(row, "id")?;
            let name = row["name"].as_str().filter(|n| !n.is_empty());
            let primary = id == "primary";
            calendars.push(Calendar {
                id: id.to_owned(),
                name: name.unwrap_or(if primary { "KakaoTalk" } else { id }).to_owned(),
                colour: row["color"].as_str().and_then(paint),
                writable: key == "calendars" && (primary || name.is_some()),
                shown: true,
            });
        }
    }
    if calendars.is_empty() {
        return Err(Trouble::Other);
    }
    let account = if known.is_empty() {
        let info = api.request(Request::get("/v1/user/access_token_info"))?;
        info["id"].as_i64().ok_or(Trouble::Other)?.to_string()
    } else {
        known.to_owned()
    };
    Ok((account, calendars))
}

fn paint(name: &str) -> Option<[u8; 3]> {
    colour(match name {
        "BLUE" => "2C88DE",
        "ROYAL_BLUE" => "2D69E0",
        "NAVY_BLUE" => "223788",
        "RED" => "D42726",
        "PINK" => "ED5683",
        "ORANGE" => "FF9429",
        "GREEN" => "149959",
        "LIME" => "7CB343",
        "OLIVE" => "A4AD15",
        "MINT" => "5CC5BE",
        "MAGENTA" => "AB47BC",
        "VIOLET" => "8A4B9B",
        "LAVENDER" => "7986CB",
        "BROWN" => "945C1F",
        "GRAY" => "666666",
        _ => return None,
    })
}

pub fn load(api: &mut Api, book: &mut Book, old: Option<&Book>, windows: &[Window], details: bool) -> Answer<()> {
    for &window in windows {
        let (mut from, until) = window.padded();
        while from < until {
            let to = (from + 31 * DAY).min(until);
            read(api, book, window, from, to)?;
            from = to;
        }
    }
    // EventBrief omits the description. Reuse it between full readings unless the brief changed.
    let mut gone = Vec::new();
    for (id, item) in &mut book.events {
        if item.title.is_none() {
            continue;
        }
        if !details
            && let Some(previous) = old.and_then(|b| b.events.get(id))
            && item.editable == previous.editable
            && item.span == previous.span
            && item.title == previous.title
        {
            item.memo.clone_from(&previous.memo);
            continue;
        }
        match get(api, &book.calendar.id, id) {
            Ok(Some(detail)) => *item = detail,
            Ok(None) | Err(Trouble::Gone) => gone.push(id.clone()),
            Err(problem) => return Err(problem),
        }
    }
    for id in gone {
        book.events.remove(&id);
    }
    Ok(())
}

fn read(api: &mut Api, book: &mut Book, window: Window, from: i64, to: i64) -> Answer<()> {
    let calendar = &book.calendar.id;
    let query = form(&[("calendar_id", calendar), ("from", &iso(from, false)), ("to", &iso(to, false)), ("limit", "1000")]);
    let mut path = format!("{EVENTS}?{query}");
    let mut seen = HashSet::new();
    let mut anonymous = HashMap::new();
    loop {
        let page = api.request(Request::get(&path))?;
        for row in list(&page, "events")? {
            let item = parse(row)?;
            if !window.includes(item.span)? {
                continue;
            }
            let id = if let Some(id) = row["id"].as_str().filter(|s| !s.is_empty()) {
                if row["calendar_id"].as_str().is_some_and(|c| c != calendar) {
                    return Err(Trouble::Other);
                }
                id.to_owned()
            } else {
                // Preserve separate simultaneous appointments, but not a second copy from the next page of dates.
                let span = item.span;
                let n = anonymous.entry((span.start, span.end, span.all_day)).or_insert(0_u32);
                *n += 1;
                format!("busy:{}:{}:{}:{n}", span.start, span.end, u8::from(span.all_day))
            };
            book.events.insert(id, item);
        }
        match page["has_next"].as_bool() {
            Some(false) => return Ok(()),
            Some(true) => {}
            None => return Err(Trouble::Other),
        }
        let url = field(&page, "after_url")?;
        let next = url.strip_prefix("https://kapi.kakao.com").ok_or(Trouble::Other)?;
        if !next.starts_with("/v2/api/calendar/events?")
            || !next.bytes().all(|c| c.is_ascii_graphic())
            || seen.len() >= 1000
            || !seen.insert(next.to_owned())
        {
            return Err(Trouble::Other);
        }
        path = next.to_owned();
    }
}

fn parse(row: &Value) -> Answer<Item> {
    let time = &row["time"];
    let span = Span::read(field(time, "start_at")?, field(time, "end_at")?, time["all_day"] == true)?;
    let id = row["id"].as_str().filter(|s| !s.is_empty());
    let repeats = row["is_recur_event"] == true || id.is_some_and(occurrence);
    let editable = row["type"] == "USER" && row["is_host"] == true && id.is_some_and(|s| !repeats || occurrence(s));
    Ok(Item {
        title: id.and_then(|_| row["title"].as_str()).map(str::to_owned),
        memo: row["description"].as_str().unwrap_or_default().to_owned(),
        span,
        editable,
        repeats,
        etag: None,
    })
}

fn occurrence(id: &str) -> bool {
    id.rsplit_once('_').is_some_and(|(_, start)| start.len() == 16 && start.as_bytes()[8] == b'T' && start.ends_with('Z'))
}

pub fn get(api: &mut Api, calendar: &str, id: &str) -> Answer<Option<Item>> {
    let path = format!("/v2/api/calendar/event?event_id={}", encode(id));
    let value = api.request(Request::get(&path))?;
    let event = &value["event"];
    if field(event, "id")? != id || field(event, "calendar_id")? != calendar {
        return Ok(None);
    }
    parse(event).map(Some)
}

fn fields(draft: &Draft, old: Option<&Item>) -> Answer<(Value, Item)> {
    if draft.title.trim().is_empty() || draft.title.chars().count() > 50 || draft.memo.chars().count() > 5000 {
        return Err(Trouble::Other);
    }
    let mut fields = json!({});
    if old.and_then(|e| e.title.as_deref()) != Some(&draft.title) {
        fields["title"] = json!(draft.title);
    }
    if old.map_or("", |e| &e.memo) != draft.memo {
        fields["description"] = if draft.memo.is_empty() { Value::Null } else { json!(draft.memo) };
    }
    let span = if let Some(item) = old
        && item.span.time()? == draft.time
    {
        item.span
    } else {
        let span = Span::written(draft.time)?;
        let limit = tsuta_index::Date { year: 2050, month: 12, day: 31 }.days() * DAY + (14 * 60 + 55) * 60;
        if span.start % 300 != 0 || span.end % 300 != 0 || span.end > limit {
            return Err(Trouble::Other);
        }
        if old.is_none_or(|item| item.span.start != span.start) {
            fields["time"]["start_at"] = json!(iso(span.start, false));
        }
        if old.is_none_or(|item| item.span.end != span.end) {
            fields["time"]["end_at"] = json!(iso(span.end, false));
        }
        if old.is_none_or(|item| item.span.all_day != span.all_day) {
            fields["time"]["all_day"] = json!(span.all_day);
        }
        span
    };
    Ok((
        fields,
        Item {
            title: Some(draft.title.clone()),
            memo: draft.memo.clone(),
            span,
            editable: true,
            repeats: old.is_some_and(|item| item.repeats),
            etag: None,
        },
    ))
}

pub fn add(api: &mut Api, calendar: &str, draft: &Draft) -> Answer<(String, Item)> {
    let (event, item) = fields(draft, None)?;
    let body = form(&[("calendar_id", calendar), ("event", &event.to_string())]);
    let row = api.request(Request::post("/v2/api/calendar/create/event", &body))?;
    Ok((field(&row, "event_id")?.to_owned(), item))
}

pub fn edit(api: &mut Api, id: &str, old: &Item, draft: Option<&Draft>) -> Answer<Option<Item>> {
    let mut args = vec![("event_id", id)];
    if old.repeats {
        if !occurrence(id) {
            return Err(Trouble::NotAllowed);
        }
        args.push(("recur_update_type", "THIS"));
    }
    let event;
    let replacement = if let Some(draft) = draft {
        let (fields, item) = fields(draft, Some(old))?;
        if fields == json!({}) {
            return Ok(Some(old.clone()));
        }
        event = fields.to_string();
        args.push(("event", &event));
        Some(item)
    } else {
        None
    };
    let reply = if replacement.is_some() {
        api.request(Request::post("/v2/api/calendar/update/event/host", &form(&args)))?
    } else {
        let path = format!("/v2/api/calendar/delete/event?{}", form(&args));
        api.request(Request { method: "DELETE", path: &path, body: "", etag: None })?
    };
    if !old.repeats && field(&reply, "event_id")? != id {
        return Err(Trouble::Other);
    }
    Ok(replacement)
}
