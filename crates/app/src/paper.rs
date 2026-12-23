//! The pages of a document below each other, and the pictures of those in sight.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::{Duration, Instant};
use trellis_files::api::{PageKey, Pages, Picture};

/// So many bytes the pictures of pages may take together.
const MOST: usize = 160 << 20;
/// The engine draws no page with more dots than this.
const MOST_DOTS: f32 = 23_900_000.0;
/// While the pages still become wider or narrower, older pictures have to do.
const PAUSE: Duration = Duration::from_millis(130);

/// How large the pages are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lay {
    /// Of the widest page.
    pub width: f32,
    /// Between two pages.
    pub gap: f32,
}

/// Where a page is, measured from the top of the first one and the left side of the widest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub top: f64,
    pub w: f32,
    pub h: f32,
}

/// What is known about the picture of a page. It may have been drawn for another width.
struct Drawn {
    width: u32,
    picture: Option<Arc<Picture>>,
}

pub struct Paper {
    about: Pages,
    widest: f32,
    /// The height of all pages above each one, and of all of them at the end, in points.
    above: Vec<f64>,
    drawn: HashMap<usize, Drawn>,
    /// What was asked for last, and since when each of them is waited for.
    asked: Vec<PageKey>,
    since: HashMap<usize, Instant>,
    /// The pages in sight and those around them. Their pictures stay.
    near: Vec<usize>,
    lay: Lay,
    /// When the pages got their present width, unless it is the first one.
    laid: Option<Instant>,
}

impl Paper {
    pub fn new(about: Pages) -> Paper {
        let mut paper = Paper {
            about: Pages { sizes: Arc::new([]), ..about },
            widest: 1.0,
            above: vec![0.0],
            drawn: HashMap::new(),
            asked: Vec::new(),
            since: HashMap::new(),
            near: Vec::new(),
            lay: Lay::default(),
            laid: None,
        };
        paper.update(about);
        paper
    }

    /// More pages became known, or the document was opened again.
    pub fn update(&mut self, about: Pages) {
        let size = |&(w, h): &(f32, f32)| (w.max(1.0), f64::from(h.max(1.0)));
        let widest = about.sizes.iter().map(|page| size(page).0).fold(1.0, f32::max);
        if !about.paper && widest != self.widest {
            // The text was written anew for another width.
            self.drawn.clear();
        }
        self.widest = widest;
        self.above.clear();
        self.above.push(0.0);
        let mut height = 0.0;
        self.above.extend(about.sizes.iter().map(|page| {
            height += size(page).1;
            height
        }));
        self.drawn.retain(|page, _| *page < about.sizes.len());
        self.about = about;
        self.asked.clear();
    }

    /// The colours changed. What is there is shown until it was drawn anew.
    pub fn recolour(&mut self) {
        self.drawn.values_mut().for_each(|drawn| drawn.width = 0);
        self.asked.clear();
    }

    /// Forgets the pictures while nobody looks at them.
    pub fn rest(&mut self) {
        self.drawn.clear();
        self.asked.clear();
    }

    pub fn count(&self) -> usize {
        self.about.sizes.len()
    }

    /// Whether pages have a ground of their own. Otherwise they are written on the glass.
    pub fn has_ground(&self) -> bool {
        self.about.paper
    }

    /// Whether all pages are known already.
    pub fn is_complete(&self) -> bool {
        self.about.complete
    }

    /// How large the pages were shown last.
    pub fn lay(&self) -> Lay {
        self.lay
    }

    /// Proportions of a page, its width for a height of one.
    pub fn shape(&self, page: usize) -> f32 {
        self.about.sizes.get(page).map_or(1.0, |(w, h)| w.max(1.0) / h.max(1.0))
    }

    fn grow(&self, lay: Lay) -> f64 {
        f64::from(lay.width) / f64::from(self.widest)
    }

    /// Of the widest page, in points.
    pub fn widest(&self) -> f32 {
        self.widest
    }

    pub fn height(&self, lay: Lay) -> f64 {
        let gaps = self.count().saturating_sub(1) as f64;
        self.above[self.count()] * self.grow(lay) + gaps * f64::from(lay.gap)
    }

    pub fn spot(&self, page: usize, lay: Lay) -> Spot {
        let grow = self.grow(lay);
        let page = page.min(self.count().saturating_sub(1));
        let w = self.about.sizes.get(page).map_or(1.0, |(w, _)| w.max(1.0)) * grow as f32;
        let next = self.above.get(page + 1).copied().unwrap_or_default();
        let top = self.above[page] * grow + page as f64 * f64::from(lay.gap);
        Spot { x: (lay.width - w) / 2.0, top, w, h: ((next - self.above[page]) * grow) as f32 }
    }

    /// The page at a height, or the one above it when there is a gap.
    pub fn page_at(&self, height: f64, lay: Lay) -> usize {
        let (grow, gap) = (self.grow(lay), f64::from(lay.gap));
        let (mut low, mut high) = (0, self.count());
        while low + 1 < high {
            let middle = (low + high) / 2;
            if self.above[middle] * grow + middle as f64 * gap <= height { low = middle } else { high = middle }
        }
        low
    }

    /// Notes how large the pages are shown now. Returns how large they were, when that was another size.
    pub fn lay_out(&mut self, lay: Lay, now: Instant) -> Option<Lay> {
        let before = std::mem::replace(&mut self.lay, lay);
        if before == lay {
            return None;
        }
        self.laid = (before.width > 0.0).then_some(now);
        self.laid.map(|_| before)
    }

    /// Where the lines at a height go when the pages are shown in another size.
    pub fn along(&self, height: f64, from: Lay, to: Lay) -> f64 {
        if from == to || from.width <= 0.0 {
            return height;
        }
        let page = self.page_at(height, from);
        let (old, new) = (self.spot(page, from), self.spot(page, to));
        let part = (height - old.top) / f64::from(old.h.max(1.0));
        new.top + part.clamp(0.0, 1.0) * f64::from(new.h)
    }

    /// The picture of a page, if there is any, and since when a better one is waited for.
    pub fn picture(&self, page: usize) -> (Option<&Arc<Picture>>, Option<Instant>) {
        let picture = self.drawn.get(&page).and_then(|drawn| drawn.picture.as_ref());
        (picture, self.since.get(&page).copied())
    }

    /// Whether the engine could not draw a page.
    pub fn is_missing(&self, page: usize) -> bool {
        self.drawn.get(&page).is_some_and(|drawn| drawn.picture.is_none() && drawn.width > 0)
    }

    /// Since when a page in sight is waited for that has no picture yet.
    pub fn waiting(&self) -> Option<Instant> {
        self.since.iter().filter(|(page, _)| self.picture(**page).0.is_none()).map(|(_, since)| *since).max()
    }

    /// So many dots a page is wide at a scale, or as many as the engine draws.
    pub fn dots(&self, page: usize, scale: f32) -> u32 {
        let most = (MOST_DOTS * self.shape(page)).sqrt().min(8192.0);
        (self.spot(page, self.lay).w * scale).round().clamp(1.0, most) as u32
    }

    /// The pictures to ask for, those in sight first, when they are others than before. The second answer
    /// tells that this has to be asked again soon.
    pub fn wish(&mut self, sight: RangeInclusive<usize>, scale: f32, now: Instant) -> (Option<Vec<PageKey>>, bool) {
        let changes = self.laid.is_some_and(|laid| now.duration_since(laid) < PAUSE);
        let (first, last) = (*sight.start(), *sight.end());
        let around = [last + 1, last + 2].into_iter().chain(first.checked_sub(1));
        // Very large pages leave no room for those out of sight.
        let mut room = MOST as f32;
        self.near.clear();
        for page in sight.chain(around).filter(|page| *page < self.above.len() - 1) {
            let width = self.dots(page, scale) as f32;
            room -= width * width / self.shape(page) * 4.0;
            if room > 0.0 || page <= last && page >= first {
                self.near.push(page);
            }
        }
        let mut waits = false;
        let mut wanted = Vec::new();
        for &page in &self.near {
            let width = self.dots(page, scale);
            match self.drawn.get(&page) {
                Some(drawn) if drawn.width >= width => {}
                Some(drawn) if changes && drawn.picture.is_some() => waits = true,
                _ => wanted.push(PageKey { page: page as u32, width }),
            }
        }
        self.since.retain(|page, _| wanted.iter().any(|key| key.page as usize == *page));
        for key in &wanted {
            self.since.entry(key.page as usize).or_insert(now);
        }
        if wanted == self.asked || waits {
            return (None, waits);
        }
        self.asked.clone_from(&wanted);
        (Some(wanted), false)
    }

    pub fn receive(&mut self, key: PageKey, picture: Option<Arc<Picture>>) {
        let page = key.page as usize;
        self.since.remove(&page);
        self.asked.retain(|asked| *asked != key);
        if page >= self.count() {
            return;
        }
        // A page that cannot be drawn larger is still shown as it was.
        let old = self.drawn.remove(&page).and_then(|drawn| drawn.picture);
        self.drawn.insert(page, Drawn { width: key.width, picture: picture.or(old) });
        let bytes = |drawn: &Drawn| drawn.picture.as_ref().map_or(0, |picture| picture.pixels.len());
        let mut sum: usize = self.drawn.values().map(bytes).sum();
        while sum > MOST {
            let far = self.drawn.keys().copied().filter(|other| *other != page && !self.near.contains(other));
            let Some(farthest) = far.max_by_key(|other| other.abs_diff(page)) else {
                return;
            };
            sum -= self.drawn.remove(&farthest).as_ref().map_or(0, bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper(sizes: &[(f32, f32)]) -> Paper {
        Paper::new(Pages { sizes: sizes.into(), complete: true, paper: true })
    }

    fn picture(width: u32, height: u32) -> Option<Arc<Picture>> {
        Some(Arc::new(Picture { width, height, pixels: vec![0; (width * height * 4) as usize] }))
    }

    const LAY: Lay = Lay { width: 200.0, gap: 10.0 };

    #[test]
    fn pages_stand_below_each_other_in_the_middle() {
        let paper = paper(&[(100.0, 150.0), (50.0, 100.0), (100.0, 50.0)]);
        assert_eq!(paper.height(LAY), 620.0);
        assert_eq!(paper.spot(1, LAY), Spot { x: 50.0, top: 310.0, w: 100.0, h: 200.0 });
        assert_eq!([0.0, 299.0, 305.0, 310.0, 519.9, 520.0, 9999.0].map(|y| paper.page_at(y, LAY)), [0, 0, 0, 1, 1, 2, 2]);
    }

    #[test]
    fn the_same_lines_stay_in_sight_when_pages_grow() {
        let now = Instant::now();
        let mut paper = paper(&[(100.0, 100.0); 4]);
        let large = Lay { width: 400.0, gap: 20.0 };
        assert_eq!((paper.lay_out(LAY, now), paper.lay_out(LAY, now)), (None, None));
        assert_eq!(paper.lay_out(large, now), Some(LAY));
        // The middle of the third page.
        assert_eq!(paper.along(420.0 + 100.0, LAY, large), 840.0 + 200.0);
        // In the gap below it.
        assert_eq!(paper.along(420.0 + 205.0, LAY, large), 840.0 + 400.0);
    }

    #[test]
    fn only_missing_pictures_are_asked_for() {
        let start = Instant::now();
        let mut paper = paper(&[(100.0, 100.0); 9]);
        paper.lay_out(LAY, start);
        let pages = |keys: Option<Vec<PageKey>>| keys.map(|keys| keys.iter().map(|key| key.page).collect::<Vec<_>>());
        let (wanted, _) = paper.wish(2..=3, 1.5, start);
        assert_eq!(wanted.as_ref().unwrap()[0], PageKey { page: 2, width: 300 });
        assert_eq!(pages(wanted), Some(vec![2, 3, 4, 5, 1]));
        assert_eq!(paper.wish(2..=3, 1.5, start), (None, false));
        paper.receive(PageKey { page: 2, width: 300 }, picture(3, 3));
        paper.receive(PageKey { page: 3, width: 300 }, None);
        assert!(paper.is_missing(3) && !paper.is_missing(2));
        assert_eq!(pages(paper.wish(2..=3, 1.5, start).0), None);
        assert_eq!(pages(paper.wish(3..=4, 1.5, start).0), Some(vec![4, 5, 6]));

        // A drawn page waits until the width stays the same. Smaller ones need no other picture.
        paper.lay_out(Lay { width: 240.0, gap: 10.0 }, start);
        assert_eq!(paper.wish(2..=2, 1.5, start), (None, true));
        assert_eq!(pages(paper.wish(2..=2, 1.5, start + PAUSE).0), Some(vec![2, 3, 4, 1]));
        paper.lay_out(Lay { width: 100.0, gap: 10.0 }, start);
        assert_eq!(pages(paper.wish(2..=2, 1.5, start + PAUSE).0), Some(vec![4, 1]));
    }

    #[test]
    fn far_pages_make_room() {
        let mut paper = paper(&[(100.0, 100.0); 40]);
        paper.lay_out(LAY, Instant::now());
        for page in 0..40 {
            paper.receive(PageKey { page, width: 2_000 }, picture(2_000, 2_000));
        }
        assert!(paper.picture(39).0.is_some() && paper.picture(30).0.is_some());
        assert!(paper.picture(0).0.is_none());
    }
}
