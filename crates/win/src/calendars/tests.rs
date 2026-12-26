use super::*;
use crate::demo::{self, DAY};
use crate::engine::Reply;
use crate::state::{Command, What};
use trellis_words::Language;
use tsuta_agenda::{News, Trouble};

fn connected() -> State {
    let mut state = demo::state(false);
    demo::calendars(&mut state, "busy-day");
    state
}

fn written() -> Command {
    Command::AddAppointment { date: DAY, begin: Some(820), length: 40, title: "새 약속".into(), memo: "온실".into() }
}

#[test]
fn occurrences_keep_one_identity_across_days_and_rescans() {
    let _turn = words::speak(Language::Korean);
    let mut state = connected();
    let before = serde_json::to_string(&state.notes).unwrap();
    assert!(!before.contains("톡캘린더") && !before.contains("야간 관측"));
    let rows = |day: i64, title: &str| state.day_plans(DAY.plus(day)).into_iter().find(|p| p.title == title);
    let trip = rows(0, "출장").unwrap();
    for day in -1..=1 {
        let plan = rows(day, "출장").unwrap();
        assert_eq!((plan.id, plan.date, plan.begin), (trip.id, DAY.plus(day), None));
    }
    assert_eq!(rows(2, "출장"), None);
    let start = rows(0, "야간 관측").unwrap();
    let end = rows(1, "야간 관측").unwrap();
    assert_eq!((start.begin, start.length, end.begin, end.length), (Some(1410), 30, Some(0), 60));
    assert_eq!(start.id, end.id);
    let at = |minute| Moment { date: DAY.plus(1), minute };
    let book = &state.calendars;
    assert!(book.in_progress(state.plan(start.id).unwrap(), at(59)));
    assert!(!book.in_progress(state.plan(start.id).unwrap(), at(60)));
    assert!(book.in_progress(state.plan(trip.id).unwrap(), at(1439)));
    let mut events = state.calendars.events_of(Service::Google);
    events.reverse();
    let mut reply = Reply::default();
    state.calendar_news(News::Events(Service::Google, events.into()), &mut reply);
    assert!(reply.changed.is_empty());
    assert_eq!(state.plan(start.id).unwrap().begin, Some(1410));
    assert_eq!(serde_json::to_string(&state.notes).unwrap(), before);
}

#[test]
fn midnight_itself_does_not_fill_the_following_day() {
    let _turn = words::speak(Language::Korean);
    let mut state = connected();
    let id = state.notes.add_plan(DAY, Some(1435), 5, "자정까지");
    assert!(!state.day_plans(DAY.plus(1)).iter().any(|p| p.id == id));
    let id = state.notes.add_plan(DAY, Some(1435), 6, "자정을 지나");
    assert_eq!(state.day_plans(DAY.plus(1)).iter().find(|p| p.id == id).unwrap().length, 1);
}

#[test]
fn an_unanswered_or_failed_add_keeps_every_word_here_once() {
    let _turn = words::speak(Language::Korean);
    let mut state = connected();
    let mut reply = Reply::default();
    let count = state.notes.plans.len();
    let Some(Delivery::Add(id, Destination::Google(calendar), draft)) = state.delivery(&written(), &mut reply) else { panic!() };
    assert_eq!(calendar, "glass");
    assert_eq!(state.plan(id).unwrap().memo, draft.memo);
    assert!(!state.calendars.editable(id));
    assert_eq!(state.notes.plans.len(), count);
    assert!(state.unfinished().unwrap().plans.iter().any(|p| p.id == id));
    assert!(state.calendar_news(News::Added(id, Err(Trouble::Offline)), &mut reply));
    assert!(!state.calendar_news(News::Added(id, Err(Trouble::Offline)), &mut reply));
    assert!(state.unfinished().is_none());
    assert_eq!(state.notes.plans.len(), count + 1);
    assert_eq!(state.plan(id).unwrap().title, draft.title);
    assert_eq!(state.plan(id).unwrap().memo, draft.memo);
    assert!(matches!(&reply.commands[..], [Command::Say(s)] if s == words::kept_here()));
}

#[test]
fn a_search_add_moves_to_the_target_without_changing_selection() {
    let _turn = words::speak(Language::Korean);
    let mut state = connected();
    let mut reply = Reply::default();
    let command = Command::AddPlan { date: DAY, begin: None, length: 60, title: "책 반납".into() };
    let Some(Delivery::Add(id, _, draft)) = state.delivery(&command, &mut reply) else { panic!() };
    let key = EventId { service: Service::Google, calendar: "glass".into(), id: "new".into() };
    let mut events = state.calendars.events_of(Service::Google);
    events.push(Event {
        id: key.clone(),
        title: Some(draft.title),
        memo: draft.memo,
        time: draft.time,
        editable: true,
        repeats: false,
    });
    state.calendar_news(News::Events(Service::Google, events.into()), &mut reply);
    state.calendar_news(News::Added(id, Ok(key.clone())), &mut reply);
    assert_eq!(state.calendars.event(id).unwrap().id, key);
    assert_eq!(state.plans().filter(|p| p.title == "책 반납").count(), 1);
    assert!(state.notes.plans.iter().all(|p| p.title != "책 반납"));
    assert!(state.unfinished().is_none());
    assert_eq!(reply.changed, [What::Notes]);
}

#[test]
fn read_only_events_stay_read_only_and_a_conflict_restores_the_server_copy() {
    let _turn = words::speak(Language::Korean);
    let mut state = connected();
    let mut reply = Reply::default();
    let anonymous = state.plans().find(|p| p.title == "톡캘린더 일정").unwrap().id;
    assert!(!state.calendars.editable(anonymous));
    assert!(matches!(state.delivery(&Command::RemovePlan(anonymous), &mut reply), Some(Delivery::Handled)));
    let mut row = state.plans().find(|p| p.title == "출장").unwrap().clone();
    let id = row.id;
    row.memo = "다른 메모".into();
    let Some(Delivery::Change(key, draft)) = state.delivery(&Command::ChangePlan(row), &mut reply) else { panic!() };
    assert_eq!(draft.time, Time::Days { first: DAY.plus(-1), count: 3 });
    assert!(!state.calendars.editable(id));
    let mut now = state.calendars.events_of(Service::Google);
    now.iter_mut().find(|event| event.id == key).unwrap().memo = "먼저 바뀐 메모".into();
    state.calendar_news(News::Events(Service::Google, now.into()), &mut reply);
    state.calendar_news(News::Changed(key, Err(Trouble::Gone)), &mut reply);
    assert_eq!(state.plan(id).unwrap().memo, "먼저 바뀐 메모");
    assert!(state.calendars.editable(id));
    assert!(matches!(&reply.commands[..], [Command::Say(text)] if text == words::calendar_trouble(Trouble::Gone)));
}

#[test]
fn only_visible_writable_calendars_are_choices_and_sign_out_clears_the_rows() {
    let _turn = words::speak(Language::Korean);
    let mut state = connected();
    assert_eq!(state.calendars.choices().count(), 3);
    let mut account = state.calendars.account(Service::Google).clone();
    if let Status::On { calendars, .. } = &mut account.status {
        calendars[1].shown = false;
    }
    let mut reply = Reply::default();
    state.calendar_news(News::Account(Service::Google, account), &mut reply);
    assert!(state.destination().is_none());
    assert!(state.settings.calendar.is_none());
    assert!(reply.changed.contains(&What::Settings));
    assert!(state.plans().all(|p| !p.title.contains("야간 온도")));
    let lost = Account { has_keys: true, status: Status::Off, trouble: Some(Trouble::SignedOut) };
    state.calendar_news(News::Account(Service::Google, lost), &mut reply);
    assert!(state.calendars.events_of(Service::Google).is_empty());
    assert!(!state.calendars.events_of(Service::Kakao).is_empty());
    assert!(state.delivery(&written(), &mut reply).is_none());
    state.apply(&written());
    assert!(state.notes.plans.iter().any(|p| p.title == "새 약속"));
}

#[test]
fn the_choice_survives_a_restart_and_old_settings_still_mean_this_pc() {
    let _turn = words::speak(Language::Korean);
    use crate::settings::Settings;
    let mut state = connected();
    state.apply(&Command::WriteTo(Some(Destination::Kakao("primary".into()))));
    let read: Settings = serde_json::from_slice(&serde_json::to_vec(&state.settings).unwrap()).unwrap();
    assert_eq!(read.calendar, state.settings.calendar);
    assert_eq!(serde_json::from_str::<Settings>("{}").unwrap().calendar, None);
    let mut reply = Reply::default();
    let command = Command::AddPlan { date: DAY, begin: Some(554), length: 30, title: "분 단위 약속".into() };
    assert!(state.delivery(&command, &mut reply).is_none());
    state.apply(&command);
    assert!(state.notes.plans.iter().any(|p| p.title == "분 단위 약속" && p.begin == Some(554)));
    assert!(matches!(&reply.commands[..], [Command::Say(s)] if s.contains("5분")));
}
