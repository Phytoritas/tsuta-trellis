//! Publish a reading only after the last page succeeds. Token rotation, on the other hand,
//! must survive a failure halfway through a reading.
use crate::api::Api;
use crate::clock::{Window, now};
use crate::http::Http;
use crate::store::{Book, Item, Saved};
use crate::{Answer, Draft, EventId, Service, Trouble, google, kakao};

pub fn read(http: &mut Http, saved: &mut Saved, service: Service, windows: &[Window], details: bool) -> Answer<()> {
    let login = saved.login.as_mut().ok_or(Trouble::SignedOut)?;
    let keys = saved.keys.as_ref().ok_or(Trouble::WrongKeys)?;
    let mut api = Api { http, service, keys, tokens: &mut login.tokens };
    let (account, calendars) = match service {
        Service::Google => google::calendars(&mut api)?,
        Service::Kakao => kakao::calendars(&mut api, &login.account)?,
    };
    let mut books = Vec::new();
    for mut calendar in calendars {
        let old = login.books.iter().find(|b| b.calendar.id == calendar.id);
        if let Some(previous) = old {
            calendar.shown = previous.calendar.shown;
        }
        let mut book = Book { calendar, events: Default::default(), cursors: Vec::new() };
        if book.calendar.shown {
            match service {
                Service::Google => google::load(&mut api, &mut book, old, windows)?,
                Service::Kakao => kakao::load(&mut api, &mut book, old, windows, details)?,
            }
        }
        books.push(book);
    }
    login.books = books;
    login.account = account;
    login.heard = Some(now());
    Ok(())
}

fn target<'a>(http: &'a mut Http, saved: &'a mut Saved, service: Service, calendar: &str) -> Answer<(Api<'a>, &'a mut Book)> {
    let login = saved.login.as_mut().ok_or(Trouble::SignedOut)?;
    let keys = saved.keys.as_ref().ok_or(Trouble::WrongKeys)?;
    let book = login.books.iter_mut().find(|b| b.calendar.id == calendar).ok_or(Trouble::Gone)?;
    if !book.calendar.writable {
        return Err(Trouble::NotAllowed);
    }
    Ok((Api { http, service, keys, tokens: &mut login.tokens }, book))
}

pub fn add(http: &mut Http, saved: &mut Saved, service: Service, calendar: String, draft: &Draft) -> Answer<EventId> {
    let (mut api, book) = target(http, saved, service, &calendar)?;
    let (id, event) = match service {
        Service::Google => google::add(&mut api, &calendar, draft)?,
        Service::Kakao => kakao::add(&mut api, &calendar, draft)?,
    };
    book.events.insert(id.clone(), event);
    Ok(EventId { service, calendar, id })
}

fn replace(book: &mut Book, id: &str, event: Option<Item>) {
    if let Some(item) = event {
        book.events.insert(id.to_owned(), item);
    } else {
        book.events.remove(id);
    }
}

pub fn edit(http: &mut Http, saved: &mut Saved, key: &EventId, draft: Option<&Draft>) -> Answer<()> {
    let (mut api, book) = target(http, saved, key.service, &key.calendar)?;
    let id = key.id.as_str();
    let old = book.events.get(id).ok_or(Trouble::Gone)?;
    if !old.editable {
        return Err(Trouble::NotAllowed);
    }
    let result = match key.service {
        Service::Google => google::edit(&mut api, &key.calendar, id, old, draft),
        Service::Kakao => {
            // Kakao has no If-Match. Compare the full event, including the description, before touching it.
            match kakao::get(&mut api, &key.calendar, id) {
                Ok(current) if current.as_ref() != Some(old) => {
                    replace(book, id, current);
                    return Err(Trouble::Gone);
                }
                Ok(_) => kakao::edit(&mut api, id, old, draft),
                Err(trouble) => Err(trouble),
            }
        }
    };
    match result {
        Ok(event) => {
            replace(book, id, event);
            Ok(())
        }
        Err(Trouble::Gone) => {
            match key.service {
                Service::Google => match google::get(&mut api, &key.calendar, id) {
                    Ok(event) => replace(book, id, event),
                    Err(Trouble::Gone) => replace(book, id, None),
                    Err(Trouble::SignedOut) => return Err(Trouble::SignedOut),
                    Err(_) => {}
                },
                Service::Kakao => replace(book, id, None),
            }
            Err(Trouble::Gone)
        }
        Err(trouble) => Err(trouble),
    }
}

pub fn revoke(http: &mut Http, service: Service, saved: &mut Saved) -> Answer<()> {
    if let (Some(keys), Some(login)) = (&saved.keys, &mut saved.login) {
        Api { http, keys, service, tokens: &mut login.tokens }.revoke()?;
    }
    Ok(())
}
