//! Expanded occurrences each have their own ID and ETag. A sync token belongs to one
//! calendar and the time window of its initial (possibly paginated) list.
use crate::api::{Api, colour, field, list};
use crate::clock::{Span, Window, iso};
use crate::http::{Request, encode};
use crate::store::{Book, Item};
use crate::{Answer, Calendar, Draft, Trouble};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

pub fn calendars(api: &mut Api) -> Answer<(String, Vec<Calendar>)> {
    let mut account = String::new();
    let mut calendars = Vec::new();
    pages(api, "/calendar/v3/users/me/calendarList?minAccessRole=reader", |value| {
        for row in list(value, "items")? {
            let id = field(row, "id")?;
            let primary = row["primary"] == true;
            if primary {
                account = id.to_owned();
            }
            calendars.push(Calendar {
                id: if primary { "primary" } else { id }.to_owned(),
                name: row["summaryOverride"].as_str().or_else(|| row["summary"].as_str()).unwrap_or(id).to_owned(),
                colour: row["backgroundColor"].as_str().and_then(|s| colour(s.trim_start_matches('#'))),
                writable: matches!(row["accessRole"].as_str(), Some("owner" | "writer" | "writerWithoutPrivateAccess")),
                shown: primary || row["selected"].as_bool().unwrap_or(true),
            });
        }
        Ok(())
    })?;
    Ok((account, calendars))
}

fn pages(api: &mut Api, url: &str, mut append: impl FnMut(&Value) -> Answer<()>) -> Answer<Option<String>> {
    let mut path = url.to_owned();
    let mut seen = HashSet::new();
    loop {
        let value = api.request(Request::get(&path))?;
        append(&value)?;
        if value.get("nextPageToken").is_none() {
            return Ok(value["nextSyncToken"].as_str().filter(|s| !s.is_empty()).map(str::to_owned));
        }
        let next = field(&value, "nextPageToken")?;
        if seen.len() >= 1000 || !seen.insert(next.to_owned()) {
            return Err(Trouble::Other);
        }
        path = format!("{url}&pageToken={}", encode(next));
    }
}

fn collection(calendar: &str) -> String {
    format!("/calendar/v3/calendars/{}/events", encode(calendar))
}

pub fn load(api: &mut Api, book: &mut Book, old: Option<&Book>, windows: &[Window]) -> Answer<()> {
    let old = old.filter(|b| b.calendar.writable == book.calendar.writable);
    for &window in windows {
        let cursor = old.and_then(|b| b.cursors.iter().find(|(w, _)| *w == window));
        let mut events = BTreeMap::new();
        if cursor.is_some()
            && let Some(previous) = old
        {
            for (id, event) in &previous.events {
                if window.includes(event.span)? {
                    events.insert(id.clone(), event.clone());
                }
            }
        }
        let token = cursor.map(|(_, token)| token.as_str());
        let result = read(api, &book.calendar, window, token, &mut events);
        let next = if matches!(result, Err(Trouble::Gone)) && token.is_some() {
            // A 410 invalidates the whole window, including pages of the failed attempt.
            events.clear();
            read(api, &book.calendar, window, None, &mut events)?
        } else {
            result?
        };
        book.cursors.push((window, next));
        book.events.extend(events);
    }
    Ok(())
}

fn read(
    api: &mut Api,
    calendar: &Calendar,
    window: Window,
    token: Option<&str>,
    events: &mut BTreeMap<String, Item>,
) -> Answer<String> {
    let url = collection(&calendar.id);
    let filter = if let Some(token) = token {
        format!("syncToken={}", encode(token))
    } else {
        let (min, max) = window.padded();
        format!("timeMin={}&timeMax={}", encode(&iso(min, false)), encode(&iso(max, false)))
    };
    let url = format!("{url}?singleEvents=true&showDeleted=true&timeZone=UTC&maxResults=1000&{filter}");
    pages(api, &url, |page| {
        for value in list(page, "items")? {
            let id = field(value, "id")?;
            if let Some(event) = parse(value)?
                && window.includes(event.span)?
            {
                events.insert(id.to_owned(), event);
            } else {
                events.remove(id);
            }
        }
        Ok(())
    })?
    .ok_or(Trouble::Other)
}

fn parse(row: &Value) -> Answer<Option<Item>> {
    let declined = row["attendees"]
        .as_array()
        .is_some_and(|people| people.iter().any(|p| p["self"] == true && p["responseStatus"] == "declined"));
    if row["status"] == "cancelled" || declined {
        return Ok(None);
    }
    let days = row["start"]["date"].is_string();
    let key = if days { "date" } else { "dateTime" };
    let span = Span::read(field(&row["start"], key)?, field(&row["end"], key)?, days)?;
    let etag = row["etag"].as_str().filter(|tag| !tag.is_empty()).map(str::to_owned);
    let editable = etag.is_some()
        && row["locked"] != true
        && (row["organizer"]["self"] == true || row["organizer"].is_null() || row["guestsCanModify"] == true)
        && matches!(row["eventType"].as_str(), None | Some("default"));
    Ok(Some(Item {
        title: row["summary"].as_str().map(str::to_owned),
        memo: row["description"].as_str().unwrap_or_default().to_owned(),
        span,
        editable,
        etag,
        repeats: row["recurringEventId"].is_string(),
    }))
}

fn fields(draft: &Draft, old: Option<&Item>) -> Answer<Value> {
    let mut body = json!({});
    if old.and_then(|e| e.title.as_deref()) != Some(&draft.title) {
        body["summary"] = json!(draft.title);
    }
    if old.map_or("", |e| &e.memo) != draft.memo {
        body["description"] = json!(draft.memo);
    }
    if old.map(|e| e.span.time()).transpose()? != Some(draft.time) {
        let span = Span::written(draft.time)?;
        let (key, other) = if span.all_day { ("date", "dateTime") } else { ("dateTime", "date") };
        for (name, value) in [("start", span.start), ("end", span.end)] {
            if let Some(item) = old {
                let previous = if name == "start" { item.span.start } else { item.span.end };
                if item.span.all_day == span.all_day && previous == value {
                    continue;
                }
                if item.span.all_day != span.all_day {
                    body[name][other] = Value::Null;
                }
            }
            body[name][key] = json!(iso(value, span.all_day));
        }
    }
    Ok(body)
}

pub fn add(api: &mut Api, calendar: &str, draft: &Draft) -> Answer<(String, Item)> {
    let body = fields(draft, None)?.to_string();
    let row = api.request(Request::post(&collection(calendar), &body))?;
    Ok((field(&row, "id")?.to_owned(), parse(&row)?.ok_or(Trouble::Gone)?))
}

pub fn get(api: &mut Api, calendar: &str, id: &str) -> Answer<Option<Item>> {
    let path = format!("{}/{}?timeZone=UTC", collection(calendar), encode(id));
    let row = api.request(Request::get(&path))?;
    if field(&row, "id")? != id {
        return Err(Trouble::Other);
    }
    parse(&row)
}

pub fn edit(api: &mut Api, calendar: &str, id: &str, old: &Item, draft: Option<&Draft>) -> Answer<Option<Item>> {
    let path = format!("{}/{}", collection(calendar), encode(id));
    let etag = Some(old.etag.as_deref().ok_or(Trouble::NotAllowed)?);
    if let Some(draft) = draft {
        let body = fields(draft, Some(old))?;
        if body == json!({}) {
            return Ok(Some(old.clone()));
        }
        let row = api.request(Request { method: "PATCH", path: &path, body: &body.to_string(), etag })?;
        if field(&row, "id")? != id {
            return Err(Trouble::Other);
        }
        parse(&row)
    } else {
        api.request(Request { method: "DELETE", path: &path, body: "", etag })?;
        Ok(None)
    }
}
