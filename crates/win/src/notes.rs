//! Things to do and appointments, in one file that several screens share.

use serde::{Deserialize, Serialize};
use tsuta_index::Date;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Todo {
    pub id: u64,
    pub text: String,
    #[serde(default)]
    pub done: bool,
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
}

/// Todos in the order they were written, plans in the order of time.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    next: u64,
    pub todos: Vec<Todo>,
    pub plans: Vec<Plan>,
}

impl Notes {
    pub fn add_todo(&mut self, text: &str) -> Option<u64> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let id = self.number();
        self.todos.push(Todo { id, text: text.to_owned(), done: false });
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
        self.plans.push(Plan { id, date, begin, length, title: title.trim().to_owned() });
        self.plans.sort_by_key(|plan| (plan.date, plan.begin));
        id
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

    fn number(&mut self) -> u64 {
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
}

impl Serialize for Plan {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let date = (self.date.year, self.date.month, self.date.day);
        Saved { id: self.id, date, begin: self.begin, length: self.length, title: self.title.clone() }.serialize(to)
    }
}

impl<'de> Deserialize<'de> for Plan {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Plan, D::Error> {
        let Saved { id, date: (year, month, day), begin, length, title } = Saved::deserialize(from)?;
        let date = Date::new(year, month, day).ok_or_else(|| serde::de::Error::custom("no such day"))?;
        Ok(Plan { id, date, begin: begin.filter(|minute| *minute < 1440), length, title })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_survive_the_file_and_stay_in_order() {
        let mut notes = Notes::default();
        let date = Date { year: 2026, month: 12, day: 25 };
        let late = notes.add_plan(date, Some(1170), 60, "가족과 저녁");
        notes.add_plan(date, None, 0, "성탄절");
        notes.add_plan(date.plus(-1), Some(630), 60, "온습도계 점검");
        let todo = notes.add_todo("  종이 두께 묻기 ").unwrap();
        assert_eq!(notes.add_todo("  "), None);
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
