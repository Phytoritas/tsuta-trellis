//! Text and tables in the preview. Notes are wrapped like a page, tables get straight columns.

use crate::canvas::{Canvas, Style, Weight};
use std::ffi::OsStr;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use trellis_files::api::Table;

/// More rows of a text file than anybody reads in a preview.
const MOST_ROWS: usize = 20_000;
/// So many rows tell how wide the columns are, and which ones hold numbers.
const MEASURED: usize = 5_000;
/// Between two columns.
const GAP: f32 = 18.0;

#[derive(Debug, Default)]
pub struct Sheet {
    pub text: String,
    /// In the panel, and in the large view above it.
    pages: [Page; 2],
    /// The cells of a table, which has no other text.
    pub grid: Option<Grid>,
    /// Only the beginning of the file is here.
    pub truncated: bool,
    /// Every letter is equally wide.
    fixed: bool,
    /// Long lines go on in the next row.
    wrapped: bool,
    /// The line somebody looks for, counted from 0.
    mark: Option<usize>,
}

/// The text cut into rows for one width.
#[derive(Debug, Default)]
pub struct Page {
    /// Start and end of the rows in the text.
    pub rows: Vec<(usize, usize)>,
    /// The rows of the line somebody looks for.
    marked: Range<usize>,
    made_for: f32,
}

#[derive(Debug)]
pub struct Grid {
    rows: Rows,
    /// The first row names the columns. It stays in sight.
    heading: bool,
    columns: [Vec<Column>; 2],
}

#[derive(Debug)]
enum Rows {
    Own(Vec<Vec<String>>),
    Shared(Arc<[Table]>, usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    pub left: f32,
    pub width: f32,
    /// Numbers stand at the right side.
    pub number: bool,
}

impl Sheet {
    pub fn new(name: &OsStr, text: &str, truncated: bool) -> Sheet {
        let extension = Path::new(name).extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        let rows = separator(&extension, text).and_then(|separator| cells(text, separator));
        if let Some((rows, whole)) = rows.filter(|(rows, _)| rows.iter().any(|row| row.len() > 1)) {
            let grid = Grid { rows: Rows::Own(rows), heading: true, columns: Default::default() };
            return Sheet { grid: Some(grid), truncated: truncated || !whole, ..Sheet::default() };
        }
        let notes = matches!(extension.as_str(), "txt" | "md" | "markdown") && !text.contains(['\t']) && !text.contains("   ");
        let code = crate::format::Kind::of(name) == crate::format::Kind::Code;
        Sheet { text: without_tabs(text), truncated, fixed: !notes, wrapped: !code, ..Sheet::default() }
    }

    /// A sheet of a workbook, or the list of what is in an archive.
    pub fn of(tables: &Arc<[Table]>, index: usize) -> Sheet {
        let Some(table) = tables.get(index) else {
            return Sheet::default();
        };
        let rows = Rows::Shared(tables.clone(), index);
        let heading = table.heading && !table.rows.is_empty() || names_columns(&table.rows);
        let grid = Grid { rows, heading, columns: Default::default() };
        Sheet { grid: Some(grid), truncated: table.truncated, ..Sheet::default() }
    }

    pub fn style(&self, large: bool) -> Style {
        match (self.grid.is_some(), self.fixed, large) {
            (true, _, false) => Style::new(12.0, Weight::Medium).tabular(),
            (true, _, true) => Style::new(13.5, Weight::Medium).tabular(),
            (_, true, false) => Style::new(12.0, Weight::Regular).fixed(),
            (_, true, true) => Style::new(13.0, Weight::Regular).fixed(),
            (_, false, false) => Style::new(13.0, Weight::Regular),
            (_, false, true) => Style::new(14.5, Weight::Regular),
        }
    }

    /// Height of a row.
    pub fn line(&self, large: bool) -> f32 {
        match (self.grid.is_some(), large) {
            (true, true) => 27.0,
            (false, true) => 22.0,
            (true, false) => 23.0,
            (false, false) => 20.0,
        }
    }

    /// Height of the names of the columns.
    pub fn head(&self, large: bool) -> f32 {
        let names = self.grid.as_ref().is_some_and(|grid| grid.heading);
        if names { self.line(large) + 3.0 } else { 0.0 }
    }

    pub fn page(&self, large: bool) -> &Page {
        &self.pages[usize::from(large)]
    }

    /// Goes to a line, counted from 0.
    pub fn look_for(&mut self, line: usize) {
        self.mark = Some(line);
        self.pages = Default::default();
    }

    /// The rows that somebody looks for, as they are counted below the names of the columns.
    pub fn marked(&self, large: bool) -> Range<usize> {
        match (&self.grid, self.mark) {
            (Some(grid), Some(line)) => line.checked_sub(usize::from(grid.heading)).map_or(0..0, |row| row..row + 1),
            (None, Some(_)) => self.page(large).marked.clone(),
            (_, None) => 0..0,
        }
    }

    /// Finds the rows of a text for a sheet of this width, and the columns of a table.
    pub fn fit(&mut self, canvas: &mut Canvas, width: f32, large: bool) {
        let style = self.style(large);
        if let Some(grid) = &mut self.grid {
            grid.fit(canvas, style, large);
            return;
        }
        let page = &mut self.pages[usize::from(large)];
        if page.made_for == width {
            return;
        }
        page.made_for = width;
        page.rows.clear();
        let mut letters = Letters::default();
        let mut begin = 0;
        for (number, line) in self.text.split_inclusive('\n').enumerate() {
            let first = page.rows.len();
            let end = begin + line.trim_end_matches(['\n', '\r']).len();
            let mut start = begin;
            if self.wrapped {
                let mut across = 0.0;
                // The last place to break, behind a space.
                let mut space = None;
                for (index, letter) in self.text[begin..end].char_indices() {
                    let index = begin + index;
                    let advance = letters.width(canvas, letter, style);
                    if letter != ' ' && across + advance > width && index > start {
                        let (cut, before) = space.take().unwrap_or((index, across));
                        page.rows.push((start, cut));
                        start = cut;
                        across -= before;
                    }
                    across += advance;
                    if letter == ' ' {
                        space = Some((index + 1, across));
                    }
                }
            }
            page.rows.push((start, end));
            if self.mark == Some(number) {
                page.marked = first..page.rows.len();
            }
            begin += line.len();
        }
    }

    /// How wide a table is. A text is as wide as its sheet.
    pub fn width(&self, large: bool) -> f32 {
        let last = self.grid.as_ref().and_then(|grid| grid.columns(large).last());
        last.map_or(0.0, |last| last.left + last.width)
    }

    /// Rows to scroll through. The names of the columns stay on top, and one more row tells that
    /// the file goes on.
    pub fn count(&self, large: bool) -> usize {
        let rows = self.grid.as_ref().map_or(self.page(large).rows.len(), |grid| grid.rows().len());
        rows + usize::from(self.truncated)
    }
}

impl Grid {
    fn all(&self) -> &[Vec<String>] {
        match &self.rows {
            Rows::Own(rows) => rows,
            Rows::Shared(tables, index) => &tables[*index].rows,
        }
    }

    pub fn names(&self) -> Option<&[String]> {
        self.all().first().filter(|_| self.heading).map(Vec::as_slice)
    }

    /// Everything below the names of the columns.
    pub fn rows(&self) -> &[Vec<String>] {
        &self.all()[usize::from(self.heading)..]
    }

    pub fn columns(&self, large: bool) -> &[Column] {
        &self.columns[usize::from(large)]
    }

    fn fit(&mut self, canvas: &mut Canvas, style: Style, large: bool) {
        if !self.columns[usize::from(large)].is_empty() {
            return;
        }
        let widest = if large { 380.0 } else { 210.0 };
        let mut letters = Letters::default();
        let mut widths: Vec<f32> = Vec::new();
        // Whether there is a number, and whether there is anything else.
        let mut kinds: Vec<(bool, bool)> = Vec::new();
        for (index, row) in self.all().iter().take(MEASURED).enumerate() {
            if row.len() > widths.len() {
                widths.resize(row.len(), 0.0);
                kinds.resize(row.len(), (false, false));
            }
            let is_name = index == 0 && self.heading;
            // Bold letters are wider.
            let grow = if is_name { 1.07 } else { 1.0 };
            for (column, cell) in row.iter().enumerate() {
                let width = cell.chars().take(80).map(|letter| letters.width(canvas, letter, style)).sum::<f32>();
                widths[column] = widths[column].max(width * grow + 1.5);
                if !is_name && !matches!(cell.trim(), "" | "NA" | "-") {
                    let number = is_number(cell);
                    kinds[column] = (kinds[column].0 || number, kinds[column].1 || !number);
                }
            }
        }
        let mut left = 0.0;
        let columns = widths.iter().zip(kinds).map(|(width, (numbers, others))| {
            let column = Column { left, width: width.clamp(12.0, widest), number: numbers && !others };
            left += column.width + GAP;
            column
        });
        self.columns[usize::from(large)] = columns.collect();
    }
}

/// The widths of single letters. A page has many letters but few different ones, and the canvas takes
/// longer to answer.
struct Letters(Vec<f32>);

impl Default for Letters {
    fn default() -> Letters {
        Letters(vec![f32::NAN; 0x1_0000])
    }
}

impl Letters {
    fn width(&mut self, canvas: &mut Canvas, letter: char, style: Style) -> f32 {
        match self.0.get_mut(letter as usize) {
            Some(known) => {
                if known.is_nan() {
                    *known = canvas.advance(letter, style);
                }
                *known
            }
            None => canvas.advance(letter, style),
        }
    }
}

fn is_number(cell: &str) -> bool {
    let plain = cell.trim().trim_end_matches('%');
    // The size of a file in the list of an archive.
    let plain = [" B", " KB", " MB", " GB"].iter().find_map(|unit| plain.strip_suffix(unit)).unwrap_or(plain);
    plain.parse::<f64>().is_ok() || plain.contains(',') && plain.replace(',', "").parse::<f64>().is_ok()
}

/// Workbooks do not say whether their first row names the columns. It does when it has a word for most of
/// them, no number, and numbers below.
fn names_columns(rows: &[Vec<String>]) -> bool {
    let Some((first, below)) = rows.split_first() else {
        return false;
    };
    let below = &below[..below.len().min(50)];
    let filled = |row: &[String]| row.iter().filter(|cell| !cell.trim().is_empty()).count();
    let widest = below.iter().map(|row| filled(row)).max().unwrap_or(0);
    let words = filled(first);
    words > 1
        && words * 3 >= widest * 2
        && !first.iter().any(|cell| is_number(cell))
        && below.iter().flatten().any(|cell| is_number(cell))
}

/// What stands between the cells, when the text is a table.
fn separator(extension: &str, text: &str) -> Option<char> {
    let lines = || text.lines().filter(|line| !line.trim().is_empty()).take(60);
    let having = |letter: char| lines().filter(|line| line.contains(letter)).count();
    let most = lines().count();
    match extension {
        "csv" => [',', ';', '\t'].into_iter().filter(|letter| having(*letter) > 0).max_by_key(|letter| having(*letter)),
        "tsv" => Some('\t'),
        _ if crate::format::Kind::of(OsStr::new(&format!("x.{extension}"))) == crate::format::Kind::Code => None,
        _ => (most > 1 && having('\t') * 2 > most).then_some('\t'),
    }
}

/// The cells of a table, and whether all rows are there. None when a quote never ends.
fn cells(text: &str, separator: char) -> Option<(Vec<Vec<String>>, bool)> {
    let mut rows = Vec::new();
    let mut row = vec![String::new()];
    let mut quoted = false;
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        let cell = row.last_mut()?;
        match letter {
            '"' if quoted && letters.peek() == Some(&'"') => {
                letters.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            '\r' => {}
            '\n' if !quoted => {
                rows.push(std::mem::replace(&mut row, vec![String::new()]));
                if rows.len() == MOST_ROWS {
                    return Some((rows, letters.peek().is_none()));
                }
            }
            '\n' | '\t' if letter != separator || quoted => cell.push(' '),
            _ if letter == separator && !quoted => row.push(String::new()),
            _ => cell.push(letter),
        }
    }
    if quoted {
        return None;
    }
    if row.len() > 1 || !row[0].is_empty() {
        rows.push(row);
    }
    Some((rows, true))
}

/// Korean, Chinese and Japanese letters are twice as wide as Latin ones.
fn place(letter: char) -> usize {
    let wide = matches!(letter,
        '\u{1100}'..='\u{115F}' | '\u{2E80}'..='\u{A4CF}' | '\u{AC00}'..='\u{D7A3}' | '\u{F900}'..='\u{FAFF}'
        | '\u{FE30}'..='\u{FE6F}' | '\u{FF00}'..='\u{FF60}' | '\u{FFE0}'..='\u{FFE6}');
    if wide { 2 } else { 1 }
}

fn without_tabs(text: &str) -> String {
    const STEP: usize = 4;
    if !text.contains('\t') {
        return text.to_owned();
    }
    let mut plain = String::with_capacity(text.len() + text.len() / 4);
    let mut across = 0;
    for letter in text.chars() {
        match letter {
            '\t' => {
                let space = STEP - across % STEP;
                plain.push_str(&" ".repeat(space));
                across += space;
            }
            _ => {
                plain.push(letter);
                across = if letter == '\n' { 0 } else { across + place(letter) };
            }
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::Device;

    fn sheet(name: &str, text: &str) -> Sheet {
        Sheet::new(OsStr::new(name), text, false)
    }

    #[test]
    fn tables_get_straight_columns() {
        let mut made = sheet("당도.csv", "나무,당도,비고\r\nT01,9.5,\"맑음, 바람\"\r\nT2,\"1,010.25\",\r\n");
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        made.fit(&mut canvas, 200.0, false);
        let grid = made.grid.as_ref().unwrap();
        assert_eq!(grid.names().unwrap(), ["나무", "당도", "비고"]);
        assert_eq!(grid.rows(), [["T01", "9.5", "맑음, 바람"], ["T2", "1,010.25", ""]]);
        let columns = grid.columns(false);
        assert_eq!(columns.iter().map(|column| column.number).collect::<Vec<_>>(), [false, true, false]);
        assert_eq!(columns[1].left, columns[0].width + GAP);
        assert_eq!((made.count(false), made.width(false)), (2, columns[2].left + columns[2].width));
        assert_eq!(sheet("log", "obs\ttime\n1\t08:00\n2\t08:05\n").grid.unwrap().rows().len(), 2);
    }

    #[test]
    fn sheets_of_a_workbook_are_read_where_they_are() {
        let rows = vec![vec!["처리".to_owned(), "값".to_owned()], vec!["대조".to_owned(), "12.5%".to_owned()]];
        let table = |heading: bool| Table { name: "시트".into(), rows: rows.clone(), heading, truncated: true };
        let tables: Arc<[Table]> = vec![table(true), table(false)].into();
        let count = |index: usize| Sheet::of(&tables, index).grid.map_or(0, |grid| grid.rows().len());
        assert_eq!([0, 1, 2].map(count), [1, 1, 0]);
        // One more row tells that there is more.
        assert_eq!(Sheet::of(&tables, 1).count(true), 2);
    }

    #[test]
    fn a_workbook_names_its_columns_in_the_first_row() {
        let names = |rows: &[&[&str]]| {
            let rows: Vec<_> = rows.iter().map(|row| row.iter().map(|cell| cell.to_string()).collect()).collect();
            names_columns(&rows)
        };
        assert!(names(&[&["나무", "당도", "비고"], &["T01", "9.5", ""]]));
        assert!(names(&[&["", "대조", "처리"], &["1주", "3", "4"]]));
        // A title above a table, numbers from the start, and a list of words.
        assert!(!names(&[&["2026년 측정", "", ""], &["T01", "9.5", "3"]]));
        assert!(!names(&[&["1", "2"], &["3", "4"]]));
        assert!(!names(&[&["이름", "소속"], &["김", "전북대"]]));
        assert!(!names(&[]));
    }

    #[test]
    fn other_text_stays_as_it_is() {
        assert_eq!(sheet("a.csv", "\"열린 따옴표,1\n2,3").text, "\"열린 따옴표,1\n2,3");
        assert!(sheet("메모.txt", "9월 17일, 맑음").grid.is_none());
        assert_eq!(sheet("a.rs", "fn a() {\n\tb();\n}").text, "fn a() {\n    b();\n}");
    }

    #[test]
    fn a_line_is_found_again_in_its_rows() {
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        let mut notes = sheet("메모.txt", "첫 줄\n길고 긴 둘째 줄은 여러 줄로 나뉩니다\n셋째 줄\n");
        notes.look_for(1);
        notes.fit(&mut canvas, 60.0, false);
        let rows = notes.marked(false);
        assert!(rows.start == 1 && rows.len() > 1 && notes.count(false) == rows.end + 1, "{rows:?}");
        let mut table = sheet("a.csv", "a,b\n1,2\n3,4\n");
        table.look_for(2);
        assert_eq!(table.marked(true), 1..2);
    }
}
