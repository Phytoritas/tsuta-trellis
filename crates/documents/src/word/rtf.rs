//! RTF is a stack of groups. Unicode control words count their fallback bytes separately.
use crate::{
    api::{Document, Trouble},
    flow::*,
};
use encoding_rs::{EUC_KR, Encoding, WINDOWS_1252};
#[derive(Clone)]
struct State {
    font: Font,
    skip: bool,
    uc: usize,
    encoding: &'static Encoding,
}
fn flush(s: &State, buf: &mut Vec<u8>, p: &mut Paragraph) {
    if !buf.is_empty() {
        if !s.skip {
            p.push(&s.encoding.decode(buf).0, &s.font)
        }
        buf.clear();
    }
}
fn finish(out: &mut Vec<Block>, p: &mut Paragraph) {
    let mut next = std::mem::take(p);
    p.base = next.base.clone();
    p.align = next.align;
    p.left = next.left;
    p.right = next.right;
    p.before = next.before;
    p.after = next.after;
    p.indent = next.indent;
    if next.runs.is_empty() {
        next.add(" ")
    }
    out.push(next.into())
}
pub(super) fn open(data: &[u8]) -> Result<Box<dyn Document>, Trouble> {
    if !data.starts_with(b"{\\rtf") || data.len() > 16 << 20 {
        return Err(Trouble::Broken);
    }
    let mut section = Section::default();
    let mut state = State {
        font: Font::default(),
        skip: false,
        uc: 1,
        encoding: WINDOWS_1252,
    };
    let mut p = Paragraph::default();
    let mut out = vec![];
    let mut stack = vec![];
    let mut buf = vec![];
    let mut i = 0;
    let mut fallback = 0;
    let mut high = None;
    while i < data.len() {
        let c = data[i];
        i += 1;
        match c {
            b'{' => {
                if stack.len() > 256 {
                    return Err(Trouble::Broken);
                }
                flush(&state, &mut buf, &mut p);
                stack.push(state.clone())
            }
            b'}' => {
                flush(&state, &mut buf, &mut p);
                state = stack.pop().ok_or(Trouble::Broken)?;
                fallback = 0;
            }
            b'\r' | b'\n' => {}
            b'\\' => {
                let byte = *data.get(i).ok_or(Trouble::Broken)?;
                if !byte.is_ascii_alphabetic() {
                    i += 1;
                    if byte == b'*' {
                        flush(&state, &mut buf, &mut p);
                        state.skip = true;
                        continue;
                    }
                    let val = match byte {
                        b'\'' => {
                            let pair = data.get(i..i + 2).ok_or(Trouble::Broken)?;
                            i += 2;
                            u8::from_str_radix(
                                std::str::from_utf8(pair).map_err(|_| Trouble::Broken)?,
                                16,
                            )
                            .map_err(|_| Trouble::Broken)?
                        }
                        b'~' => b' ',
                        b'{' | b'}' | b'\\' => byte,
                        _ => continue,
                    };
                    if fallback > 0 {
                        fallback -= 1
                    } else if !state.skip {
                        buf.push(val)
                    }
                    continue;
                }
                flush(&state, &mut buf, &mut p);
                let start = i;
                while data.get(i).is_some_and(u8::is_ascii_alphabetic) {
                    i += 1
                }
                let word = &data[start..i];
                let start = i;
                if data.get(i) == Some(&b'-') {
                    i += 1
                }
                while data.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1
                }
                let arg = std::str::from_utf8(&data[start..i])
                    .ok()
                    .and_then(|s| s.parse::<i32>().ok())
                    .unwrap_or(1);
                if data.get(i) == Some(&b' ') {
                    i += 1
                }
                if word == b"bin" {
                    i = i.saturating_add(arg.max(0) as usize);
                    continue;
                }
                if state.skip {
                    continue;
                }
                let value = arg as f32 / 20.;
                match word {
                    b"fonttbl" | b"colortbl" | b"stylesheet" | b"info" | b"pict" | b"object"
                    | b"fldinst" | b"header" | b"footer" | b"listtable" | b"listoverridetable"
                    | b"filetbl" | b"generator" | b"datastore" | b"xmlnstbl" => state.skip = true,
                    b"ansicpg" => {
                        state.encoding = if arg == 949 {
                            EUC_KR
                        } else {
                            Encoding::for_label(format!("windows-{arg}").as_bytes())
                                .unwrap_or(WINDOWS_1252)
                        }
                    }
                    b"uc" => state.uc = arg.clamp(0, 32) as usize,
                    b"u" => {
                        let unit = arg as u16;
                        if (0xd800..=0xdbff).contains(&unit) {
                            high = Some(unit)
                        } else {
                            let s = if let Some(lead) = high.take() {
                                String::from_utf16_lossy(&[lead, unit])
                            } else {
                                String::from_utf16_lossy(&[unit])
                            };
                            p.push(&s, &state.font)
                        }
                        fallback = state.uc
                    }
                    b"par" | b"row" => finish(&mut out, &mut p),
                    b"page" => {
                        if !p.runs.is_empty() {
                            finish(&mut out, &mut p)
                        }
                        out.push(Block::Page)
                    }
                    b"line" => p.push("\n", &state.font),
                    b"tab" | b"cell" => p.push("\t", &state.font),
                    b"bullet" => p.push("• ", &state.font),
                    b"emdash" => p.push("—", &state.font),
                    b"endash" => p.push("–", &state.font),
                    b"plain" => state.font = Font::default(),
                    b"b" => state.font.bold = arg != 0,
                    b"i" => state.font.italic = arg != 0,
                    b"ul" => state.font.underline = arg != 0,
                    b"ulnone" => state.font.underline = false,
                    b"strike" => state.font.strike = arg != 0,
                    b"super" => state.font.script = 1,
                    b"sub" => state.font.script = -1,
                    b"nosupersub" => state.font.script = 0,
                    b"fs" => state.font.size = arg as f32 / 2.,
                    b"pard" => {
                        if !p.runs.is_empty() {
                            finish(&mut out, &mut p)
                        }
                        p = Paragraph::default()
                    }
                    b"qc" => p.align = Align::Center,
                    b"qr" => p.align = Align::Right,
                    b"qj" => p.align = Align::Justify,
                    b"ql" => p.align = Align::Left,
                    b"li" => p.left = value,
                    b"ri" => p.right = value,
                    b"fi" => p.indent = value,
                    b"sb" => p.before = value,
                    b"sa" => p.after = value,
                    b"paperh" => section.size.1 = value,
                    b"paperw" => section.size.0 = value,
                    b"margl" => section.margin[0] = value,
                    b"margt" => section.margin[1] = value,
                    b"margr" => section.margin[2] = value,
                    b"margb" => section.margin[3] = value,
                    _ => {}
                }
            }
            _ if fallback > 0 => fallback -= 1,
            _ if !state.skip => buf.push(c),
            _ => {}
        }
        if out.len() > 50_000 || p.runs.len() > 80_000 {
            break;
        }
    }
    flush(&state, &mut buf, &mut p);
    if !p.runs.is_empty() {
        out.push(p.into())
    }
    Book::open(out, section, true)
}
