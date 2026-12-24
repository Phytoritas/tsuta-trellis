//! Pieces of time with one window in front, and what can be read from them.

use super::clock::Date;
use serde::{Deserialize, Serialize};

/// Shorter looks at a window are left out.
const SHORTEST: u64 = 3;
/// The same window after so short a time is still the same piece of work.
const CLOSE: u64 = 10;

/// Times are seconds since 1970.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub from: u64,
    pub to: u64,
    /// The path of the program, or its name in Windows.
    pub program: String,
    pub title: String,
}

impl Span {
    pub fn seconds(&self) -> u64 {
        self.to.saturating_sub(self.from)
    }

    fn is_same_work(&self, other: &Span) -> bool {
        self.program == other.program && self.title == other.title
    }
}

/// How long something was in front.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Used {
    pub program: String,
    pub title: String,
    pub seconds: u64,
}

/// What was in front between two moments, the longest first.
pub fn used(spans: &[Span], from: u64, to: u64) -> Vec<Used> {
    let mut all: Vec<Used> = Vec::new();
    for span in spans {
        let seconds = span.to.min(to).saturating_sub(span.from.max(from));
        if seconds == 0 {
            continue;
        }
        match all
            .iter_mut()
            .find(|used| used.program == span.program && used.title == span.title)
        {
            Some(used) => used.seconds += seconds,
            None => all.push(Used {
                program: span.program.clone(),
                title: span.title.clone(),
                seconds,
            }),
        }
    }
    all.sort_by_key(|used| std::cmp::Reverse(used.seconds));
    all
}

/// Longer pieces of work for the path of a day. A short look at something else belongs to the work around it,
/// and a break ends the piece.
pub fn stretches(spans: &[Span], shortest: u64, longest_break: u64) -> Vec<Span> {
    let mut joined: Vec<Span> = Vec::new();
    for span in spans {
        match joined.last_mut() {
            Some(last) if last.is_same_work(span) && span.from <= last.to + longest_break => {
                last.to = span.to
            }
            _ => joined.push(span.clone()),
        }
    }
    // The shortest look is taken into its longer neighbour first, until only real pieces are left.
    loop {
        let short = (0..joined.len()).filter(|&index| joined[index].seconds() < shortest);
        let touches =
            |one: usize, other: usize| joined[other].from <= joined[one].to + longest_break;
        let neighbour = |index: usize| {
            let before = index
                .checked_sub(1)
                .filter(|&before| touches(before, index));
            let after =
                Some(index + 1).filter(|&after| after < joined.len() && touches(index, after));
            before
                .into_iter()
                .chain(after)
                .max_by_key(|&other| joined[other].seconds())
        };
        let next = short
            .filter_map(|index| Some((index, neighbour(index)?)))
            .min_by_key(|(index, _)| joined[*index].seconds());
        let Some((index, into)) = next else { break };
        let (from, to) = (
            joined[index].from.min(joined[into].from),
            joined[index].to.max(joined[into].to),
        );
        (joined[into].from, joined[into].to) = (from, to);
        joined.remove(index);
        let place = into.min(index);
        if place > 0
            && joined[place - 1].is_same_work(&joined[place])
            && joined[place].from <= joined[place - 1].to + longest_break
        {
            joined[place - 1].to = joined[place].to;
            joined.remove(place);
        } else if place + 1 < joined.len()
            && joined[place].is_same_work(&joined[place + 1])
            && joined[place + 1].from <= joined[place].to + longest_break
        {
            joined[place].to = joined[place + 1].to;
            joined.remove(place + 1);
        }
    }
    joined.retain(|span| span.seconds() >= shortest);
    joined
}

/// Joins pieces that were written separately only to be safe.
pub(super) fn tidied(spans: Vec<Span>) -> Vec<Span> {
    let mut tidy: Vec<Span> = Vec::with_capacity(spans.len());
    for span in spans {
        match tidy.last_mut() {
            Some(last) if last.is_same_work(&span) && span.from <= last.to + CLOSE => {
                last.to = last.to.max(span.to)
            }
            _ => tidy.push(span),
        }
    }
    tidy
}

/// Follows the window in front and cuts the time into pieces.
#[derive(Debug, Default)]
pub(super) struct Recorder {
    current: Option<Span>,
}

impl Recorder {
    /// Something is in front now, or nothing that may be recorded. Returns the finished pieces.
    pub fn front(&mut self, now: u64, work: Option<(String, String)>) -> Vec<Span> {
        if let (Some(current), Some((program, title))) = (&mut self.current, &work)
            && current.program == *program
            && current.title == *title
        {
            current.to = now.max(current.from);
            return Vec::new();
        }
        let finished = self.stop(now);
        self.current = work.map(|(program, title)| Span {
            from: now,
            to: now,
            program,
            title,
        });
        finished
    }

    /// The user went away at this moment, which may already lie in the past.
    pub fn stop(&mut self, at: u64) -> Vec<Span> {
        let Some(mut span) = self.current.take() else {
            return Vec::new();
        };
        span.to = at.max(span.from);
        if span.seconds() < SHORTEST {
            Vec::new()
        } else {
            by_day(span)
        }
    }

    /// Everything up to now, without ending the current piece. Protects against a sudden end.
    pub fn save_point(&mut self, now: u64) -> Vec<Span> {
        let next = self.current.clone();
        let finished = self.stop(now);
        self.current = next.map(|span| {
            if finished.is_empty() {
                span
            } else {
                Span {
                    from: now,
                    to: now,
                    ..span
                }
            }
        });
        finished
    }
}

/// Every day has a file of its own, so a piece over midnight is cut there.
fn by_day(mut span: Span) -> Vec<Span> {
    let mut parts = Vec::new();
    loop {
        let end = Date::of(span.from).end();
        if span.to <= end || end <= span.from {
            parts.push(span);
            return parts;
        }
        parts.push(Span {
            to: end,
            ..span.clone()
        });
        span.from = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(from: u64, to: u64, title: &str) -> Span {
        Span {
            from,
            to,
            program: "p".into(),
            title: title.into(),
        }
    }

    fn work(title: &str) -> Option<(String, String)> {
        Some(("p".into(), title.into()))
    }

    /// Noon of some day, far from midnight in every part of the world that matters here.
    fn noon() -> u64 {
        Date::parse("2026-12-24").unwrap().begin() + 12 * 3600
    }

    #[test]
    fn time_is_cut_where_the_window_changes() {
        let (mut recorder, start) = (Recorder::default(), noon());
        assert!(recorder.front(start, work("a")).is_empty());
        assert!(recorder.front(start + 50, work("a")).is_empty());
        assert_eq!(
            recorder.front(start + 60, work("b")),
            [span(start, start + 60, "a")]
        );
        // A look of one second is no work.
        assert!(recorder.front(start + 61, work("c")).is_empty());
        assert_eq!(
            recorder.stop(start + 90),
            [span(start + 61, start + 90, "c")]
        );
        assert!(recorder.stop(start + 99).is_empty());
    }

    #[test]
    fn a_save_point_loses_nothing() {
        let (mut recorder, start) = (Recorder::default(), noon());
        recorder.front(start, work("a"));
        let mut all = recorder.save_point(start + 300);
        assert!(recorder.current.is_some());
        all.extend(recorder.stop(start + 400));
        assert_eq!(all.len(), 2);
        assert_eq!(tidied(all), [span(start, start + 400, "a")]);
    }

    #[test]
    fn midnight_cuts_a_piece() {
        let end = Date::parse("2026-12-24").unwrap().end();
        let mut recorder = Recorder::default();
        recorder.front(end - 100, work("a"));
        assert_eq!(
            recorder.stop(end + 50),
            [span(end - 100, end, "a"), span(end, end + 50, "a")]
        );
    }

    #[test]
    fn the_longest_work_comes_first() {
        let spans = [
            span(0, 100, "a"),
            span(100, 130, "b"),
            span(130, 190, "a"),
            span(200, 260, "b"),
        ];
        let titles: Vec<_> = used(&spans, 50, 250)
            .into_iter()
            .map(|used| (used.title, used.seconds))
            .collect();
        assert_eq!(titles, [("a".to_owned(), 110), ("b".to_owned(), 80)]);
        assert!(used(&spans, 190, 200).is_empty());
    }

    #[test]
    fn short_looks_belong_to_the_work_around_them() {
        let spans = [
            span(0, 1_000, "a"),
            span(1_000, 1_030, "b"),
            span(1_030, 2_000, "a"),
            span(2_000, 4_000, "c"),
        ];
        assert_eq!(
            stretches(&spans, 300, 120),
            [span(0, 2_000, "a"), span(2_000, 4_000, "c")]
        );
        // A break stays a break.
        let spans = [
            span(0, 1_000, "a"),
            span(5_000, 6_000, "a"),
            span(9_000, 9_010, "b"),
        ];
        assert_eq!(
            stretches(&spans, 300, 120),
            [span(0, 1_000, "a"), span(5_000, 6_000, "a")]
        );
        assert!(stretches(&[], 300, 120).is_empty());
    }
}
