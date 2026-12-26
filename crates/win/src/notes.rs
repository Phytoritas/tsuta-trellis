//! Things to do and appointments, in one file that several screens share.

use serde::{Deserialize, Serialize};
use tsuta_index::Date;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Todo {
    pub id: u64,
    pub text: String,
    #[serde(default)]
    pub done: bool,
    #[serde(default, with = "day")]
    pub date: Option<Date>,
    /// Minutes since midnight.
    #[serde(default)]
    pub minute: Option<u16>,
    /// Seconds since 1970, None for a task from before this was written down.
    #[serde(default)]
    pub created: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub id: u64,
    pub date: Date,
    /// Minutes since midnight, None for the whole day.
    pub begin: Option<u16>,
    /// Minutes.
    pub length: u16,
    pub title: String,
    pub memo: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memo {
    pub id: u64,
    pub title: String,
    pub text: String,
    /// Seconds since 1970.
    pub changed: i64,
}

/// Todos in the order they were written, plans in the order of time.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    next: u64,
    pub todos: Vec<Todo>,
    pub plans: Vec<Plan>,
    pub memos: Vec<Memo>,
}

impl Notes {
    pub fn add_todo(&mut self, text: &str, created: i64) -> Option<u64> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let id = self.number();
        let created = Some(created);
        self.todos.push(Todo { id, text: text.to_owned(), done: false, date: None, minute: None, created });
        Some(id)
    }

    pub fn todo(&mut self, id: u64) -> Option<&mut Todo> {
        self.todos.iter_mut().find(|todo| todo.id == id)
    }

    pub fn remove_todo(&mut self, id: u64) {
        self.todos.retain(|todo| todo.id != id);
    }

    pub fn add_plan(&mut self, date: Date, begin: Option<u16>, length: u16, title: &str) -> u64 {
        let id = self.number();
        self.plans.push(Plan { id, date, begin, length, title: title.trim().to_owned(), memo: String::new() });
        self.plans.sort_by_key(|plan| (plan.date, plan.begin));
        id
    }

    pub fn add_memo(&mut self, title: &str, text: &str, changed: i64) -> Option<u64> {
        if title.trim().is_empty() && text.trim().is_empty() {
            return None;
        }
        let id = self.number();
        self.memos.insert(0, Memo { id, title: title.trim().into(), text: text.into(), changed });
        Some(id)
    }

    pub fn remove_plan(&mut self, id: u64) {
        self.plans.retain(|plan| plan.id != id);
    }

    pub fn plans_of(&self, date: Date) -> impl Iterator<Item = &Plan> {
        self.plans.iter().filter(move |plan| plan.date == date)
    }

    /// How many things are left to do.
    pub fn left(&self) -> usize {
        self.todos.iter().filter(|todo| !todo.done).count()
    }

    /// Pending calendar writes and accepted ones keep this number too.
    pub(crate) fn last_number(&self) -> u64 {
        self.next
    }

    pub(crate) fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
}

/// A plan in the file.
#[derive(Serialize, Deserialize)]
struct Saved {
    id: u64,
    date: (i32, u8, u8),
    begin: Option<u16>,
    length: u16,
    title: String,
    #[serde(default)]
    memo: String,
}

impl Serialize for Plan {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let date = (self.date.year, self.date.month, self.date.day);
        Saved { id: self.id, date, begin: self.begin, length: self.length, title: self.title.clone(), memo: self.memo.clone() }
            .serialize(to)
    }
}

impl<'de> Deserialize<'de> for Plan {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Plan, D::Error> {
        let Saved { id, date: (year, month, day), begin, length, title, memo } = Saved::deserialize(from)?;
        let date = Date::new(year, month, day).ok_or_else(|| serde::de::Error::custom("no such day"))?;
        Ok(Plan { id, date, begin: begin.filter(|minute| *minute < 1440), length, title, memo })
    }
}

mod day {
    use super::*;
    pub fn serialize<S: serde::Serializer>(date: &Option<Date>, to: S) -> Result<S::Ok, S::Error> {
        date.map(|d| (d.year, d.month, d.day)).serialize(to)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Date>, D::Error> {
        Option::<(i32, u8, u8)>::deserialize(from)?
            .map(|(y, m, d)| Date::new(y, m, d).ok_or_else(|| serde::de::Error::custom("no such day")))
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_notes_keep_ids_text_times_and_completion() {
        let old = r#"{"next":13,"todos":[{"id":10,"text":"기록","done":true}],"plans":[{"id":13,"date":[2026,12,25],"begin":0,"length":45,"title":"온실"}]}"#;
        let mut notes: Notes = serde_json::from_str(old).unwrap();
        let todo = Todo { id: 10, text: "기록".into(), done: true, date: None, minute: None, created: None };
        assert_eq!(notes.todos[0], todo);
        let plan = &notes.plans[0];
        assert_eq!(
            (plan.id, plan.date, plan.begin, plan.length, plan.title.as_str(), plan.memo.as_str()),
            (13, Date::new(2026, 12, 25).unwrap(), Some(0), 45, "온실", "")
        );
        assert_eq!(notes.add_memo("제목", "한 줄\n두 줄", 42), Some(14));
        notes.todos[0].date = Some(notes.plans[0].date);
        notes.todos[0].minute = Some(0);
        notes.plans[0].memo = "함께".into();
        assert_eq!(serde_json::from_slice::<Notes>(&serde_json::to_vec(&notes).unwrap()).unwrap(), notes);
    }

    #[test]
    fn notes_survive_the_file_and_stay_in_order() {
        let mut notes = Notes::default();
        let date = Date { year: 2026, month: 12, day: 25 };
        let late = notes.add_plan(date, Some(1170), 60, "가족과 저녁");
        notes.add_plan(date, None, 0, "성탄절");
        notes.add_plan(date.plus(-1), Some(630), 60, "온습도계 점검");
        let todo = notes.add_todo("  종이 두께 묻기 ", 42).unwrap();
        assert_eq!(notes.add_todo("  ", 42), None);
        notes.todo(todo).unwrap().done = true;
        let read: Notes = serde_json::from_str(&serde_json::to_string(&notes).unwrap()).unwrap();
        assert_eq!(read, notes);
        assert_eq!((read.left(), read.todos[0].text.as_str()), (0, "종이 두께 묻기"));
        let titles: Vec<_> = read.plans.iter().map(|plan| plan.title.as_str()).collect();
        assert_eq!(titles, ["온습도계 점검", "성탄절", "가족과 저녁"]);
        notes.remove_plan(late);
        assert_eq!(notes.plans_of(date).count(), 1);
    }
}
