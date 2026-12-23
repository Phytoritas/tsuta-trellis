//! Calamine returns typed cells for all readers. For binary workbooks it
//! omits the display masks, so read only their XF references and formats.
use calamine::Data;
use ssfmt::FormatOptions;
use std::{
    collections::HashMap,
    io::{Cursor, Read},
};

type Cells = HashMap<(u32, u32), u16>;
#[derive(Default)]
pub struct Formats {
    codes: HashMap<u16, String>,
    xf: Vec<u16>,
    sheets: Vec<Cells>,
}
impl Formats {
    pub fn shown(
        &self,
        index: usize,
        at: (u32, u32),
        value: &Data,
        options: &FormatOptions,
    ) -> Option<String> {
        let fmt = *self.sheets.get(index)?.get(&at)?;
        let n = match value {
            Data::Int(i) => *i as f64,
            Data::Float(n) => *n,
            Data::DateTime(dt) => dt.as_f64(),
            _ => return None,
        };
        if let Some(code) = self.codes.get(&fmt) {
            ssfmt::format(n, code, options).ok()
        } else {
            ssfmt::format_with_id(n, fmt as u32, options).ok()
        }
    }
    fn put(&mut self, index: usize, row: u32, col: u32, style: usize) {
        if let Some(&id) = self.xf.get(style)
            && id != 0
            && let Some(sheet) = self.sheets.get_mut(index)
            && sheet.len() < super::CELLS
        {
            sheet.insert((row, col), id);
        }
    }
}
fn u16_at(data: &[u8], n: usize) -> u16 {
    u16::from_le_bytes([data[n], data[n + 1]])
}
fn u32_at(data: &[u8], n: usize) -> u32 {
    u32::from_le_bytes(data[n..n + 4].try_into().unwrap())
}
fn records(mut data: &[u8], mut visit: impl FnMut(u16, &[u8])) {
    while data.len() >= 4 {
        let len = u16_at(data, 2) as usize;
        let Some(record) = data.get(4..4 + len) else {
            break;
        };
        let typ = u16_at(data, 0);
        if typ == 10 {
            break;
        }
        visit(typ, record);
        data = &data[4 + len..];
    }
}
pub fn xls(bytes: &[u8]) -> Option<Formats> {
    let mut file = cfb::CompoundFile::open(Cursor::new(bytes)).ok()?;
    let stream = file
        .open_stream("Workbook")
        .or_else(|_| file.open_stream("Book"))
        .ok()?;
    let mut data = Vec::new();
    stream.take(96 << 20).read_to_end(&mut data).ok()?;
    let mut result = Formats::default();
    let mut offsets = Vec::new();
    records(&data, |kind, b| match kind {
        0x85 if b.len() >= 4 => offsets.push(u32_at(b, 0) as usize),
        0xe0 if b.len() >= 4 => result.xf.push(u16_at(b, 2)),
        0x41e if b.len() >= 5 => {
            let n = u16_at(b, 2) as usize;
            let text = if b[4] & 1 == 0 {
                b.get(5..5 + n)
                    .map(|s| s.iter().map(|c| *c as char).collect())
            } else {
                b.get(5..5 + n * 2)
                    .map(|s| encoding_rs::UTF_16LE.decode(s).0.into_owned())
            };
            if let Some(text) = text {
                result.codes.insert(u16_at(b, 0), text);
            }
        }
        _ => {}
    });
    for (index, offset) in offsets.into_iter().enumerate() {
        result.sheets.push(Cells::new());
        records(data.get(offset..)?, |kind, b| {
            if b.len() < 6 {
                return;
            }
            let row = u16_at(b, 0) as u32;
            let col = u16_at(b, 2) as u32;
            match kind {
                0x203 | 0x27e | 6 => result.put(index, row, col, u16_at(b, 4) as usize),
                0xbd => {
                    for (pos, cell) in b[4..].as_chunks::<6>().0.iter().enumerate() {
                        result.put(index, row, col + pos as u32, u16_at(cell, 0) as usize)
                    }
                }
                _ => {}
            }
        });
    }
    Some(result)
}
fn varint(data: &mut &[u8]) -> Option<usize> {
    let mut n = 0;
    for shift in [0, 7, 14, 21] {
        let (&b, rest) = data.split_first()?;
        *data = rest;
        n |= ((b & 127) as usize) << shift;
        if b < 128 {
            return Some(n);
        }
    }
    None
}
fn binary(mut data: &[u8], mut visitor: impl FnMut(usize, &[u8])) -> Option<()> {
    while !data.is_empty() {
        let id = varint(&mut data)?;
        let len = varint(&mut data)?;
        visitor(id, data.get(..len)?);
        data = &data[len..];
    }
    Some(())
}
fn wide(b: &[u8]) -> Option<(String, &[u8])> {
    if b.len() < 4 {
        return None;
    }
    let n = 4 + u32_at(b, 0) as usize * 2;
    Some((
        encoding_rs::UTF_16LE.decode(b.get(4..n)?).0.into_owned(),
        &b[n..],
    ))
}
pub fn xlsb(bytes: &[u8]) -> Option<Formats> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut part = |name: &str| {
        let entry = zip.by_name(name).ok()?;
        if entry.size() > 64 << 20 {
            return None;
        }
        let mut data = Vec::new();
        entry.take(64 << 20).read_to_end(&mut data).ok()?;
        Some(data)
    };
    let mut result = Formats::default();
    let mut styles = false;
    binary(&part("xl/styles.bin")?, |kind, b| match kind {
        0x269 => styles = true,
        0x26a => styles = false,
        0x2f if styles && b.len() >= 4 => result.xf.push(u16_at(b, 2)),
        0x2c if b.len() >= 6 => {
            if let Some((s, _)) = wide(&b[2..]) {
                result.codes.insert(u16_at(b, 0), s);
            }
        }
        _ => {}
    })?;
    let rels = part("xl/_rels/workbook.bin.rels")?;
    let xml = roxmltree::Document::parse(std::str::from_utf8(&rels).ok()?).ok()?;
    let links: HashMap<_, _> = xml
        .descendants()
        .filter_map(|e| Some((e.attribute("Id")?, e.attribute("Target")?)))
        .collect();
    let mut paths = Vec::new();
    binary(&part("xl/workbook.bin")?, |kind, b| {
        if kind == 0x9c
            && b.len() >= 12
            && let Some((id, _)) = wide(&b[8..])
        {
            paths.push(id)
        }
    })?;
    for (index, id) in paths.into_iter().enumerate() {
        result.sheets.push(Cells::new());
        let Some(target) = links.get(id.as_str()) else {
            continue;
        };
        let path = if let Some(p) = target.strip_prefix('/') {
            p.to_string()
        } else {
            format!("xl/{target}")
        };
        let Some(data) = part(&path) else { continue };
        let mut row = 0;
        binary(&data, |kind, b| match kind {
            0 if b.len() >= 4 => row = u32_at(b, 0),
            2 | 5 | 9 if b.len() >= 8 => {
                result.put(index, row, u32_at(b, 0), (u32_at(b, 4) & 0xffffff) as usize)
            }
            _ => {}
        })?;
    }
    Some(result)
}

// ODS stores the original displayed text alongside its numeric value.
pub fn ods(bytes: &[u8]) -> Option<Vec<HashMap<(u32, u32), String>>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut xml = String::new();
    zip.by_name("content.xml")
        .ok()?
        .take(32 << 20)
        .read_to_string(&mut xml)
        .ok()?;
    let doc = roxmltree::Document::parse(&xml).ok()?;
    let mut all = Vec::new();
    let mut remaining = super::CELLS;
    let repeat = |node: roxmltree::Node<'_, '_>, name: &str| {
        node.attributes()
            .find(|a| a.name() == name)
            .and_then(|a| a.value().parse::<u32>().ok())
            .unwrap_or(1)
            .clamp(1, 1_048_576)
    };
    for table in doc.descendants().filter(|e| e.tag_name().name() == "table") {
        let mut values = HashMap::new();
        let mut y = 0u32;
        for row in table
            .descendants()
            .filter(|e| e.tag_name().name() == "table-row")
        {
            let rows = repeat(row, "number-rows-repeated");
            let mut x = 0u32;
            for cell in row
                .children()
                .filter(|e| matches!(e.tag_name().name(), "table-cell" | "covered-table-cell"))
            {
                let cols = repeat(cell, "number-columns-repeated");
                if remaining > 0
                    && cell.attributes().any(|a| {
                        a.name() == "value-type"
                            && matches!(
                                a.value(),
                                "date" | "time" | "float" | "percentage" | "currency"
                            )
                    })
                    && let Some(text) = cell
                        .children()
                        .find(|e| e.tag_name().name() == "p")
                        .and_then(|p| p.text())
                        .filter(|s| !s.is_empty())
                {
                    for dy in 0..rows.min(remaining as u32) {
                        for dx in 0..cols.min(remaining as u32) {
                            values.insert(
                                (y.saturating_add(dy), x.saturating_add(dx)),
                                text.to_owned(),
                            );
                            remaining -= 1;
                        }
                        if remaining == 0 {
                            break;
                        }
                    }
                }
                x = x.saturating_add(cols);
            }
            y = y.saturating_add(rows);
        }
        all.push(values);
    }
    Some(all)
}
