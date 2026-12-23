use crate::{
    api::{Document, Trouble},
    flow::{package::*, *},
};
use roxmltree::Node;
use std::collections::HashMap;
type N<'a> = Node<'a, 'a>;
struct Reader<'a> {
    pkg: Package,
    theme: Theme,
    styles: HashMap<&'a str, N<'a>>,
    nums: HashMap<(&'a str, usize), N<'a>>,
    counts: HashMap<String, [u32; 9]>,
    notes: HashMap<&'a str, N<'a>>,
    base: Paragraph,
}
fn enabled(node: N) -> bool {
    !matches!(node.val(), "false" | "off" | "0" | "none")
}
fn font(node: N, f: &mut Font, t: &Theme) {
    for a in node.elements() {
        match a.name() {
            "sz" if a.num("val") > 0. => f.size = a.num("val") / 2.,
            "rFonts" => {
                let name = a.attr("ascii");
                let east = a.attr("eastAsia");
                let theme = a.attr("asciiTheme");
                if !name.is_empty() {
                    f.family = name.into()
                } else if theme.starts_with("minor") {
                    f.family = t.minor.clone()
                } else if theme.starts_with("major") {
                    f.family = t.major.clone()
                }
                if !east.is_empty() {
                    f.east = east.into()
                } else if !a.attr("eastAsiaTheme").is_empty() {
                    f.east = t.east.clone()
                }
            }
            "b" => f.bold = enabled(a),
            "i" => f.italic = enabled(a),
            "u" => f.underline = enabled(a),
            "strike" | "dstrike" => f.strike = enabled(a),
            "color" => {
                f.color = rgb(a.val())
                    .or_else(|| t.get(a.attr("themeColor")))
                    .unwrap_or(0)
            }
            "vertAlign" => {
                f.script = match a.val() {
                    "superscript" => 1,
                    "subscript" => -1,
                    _ => 0,
                }
            }
            "highlight" => {
                f.highlight = match a.val() {
                    "yellow" => Some(0xffff00),
                    "cyan" => Some(0x00ffff),
                    "green" => Some(0x00ff00),
                    "red" => Some(0xff0000),
                    _ => None,
                }
            }
            "shd" => f.highlight = rgb(a.attr("fill")),
            _ => {}
        }
    }
}
fn props(p: &mut Paragraph, pr: N) {
    for a in pr.elements() {
        let has = |s| !a.attr(s).is_empty();
        match a.name() {
            "jc" => {
                p.align = match a.val() {
                    "right" | "end" => Align::Right,
                    "center" => Align::Center,
                    "both" | "distribute" => Align::Justify,
                    _ => Align::Left,
                }
            }
            "spacing" => {
                if has("before") {
                    p.before = a.num("before") / 20.
                }
                if has("after") {
                    p.after = a.num("after") / 20.
                }
                if has("line") {
                    let line = a.num("line");
                    match a.attr("lineRule") {
                        "exact" => p.line = line / 20.,
                        "atLeast" => p.line = -line / 20.,
                        _ => {
                            p.line = 0.;
                            p.spacing = (line / 240.).clamp(0.5, 10.)
                        }
                    }
                }
            }
            "ind" => {
                if has("left") || has("start") {
                    p.left = (a.num("left") + a.num("start")) / 20.
                }
                if has("right") || has("end") {
                    p.right = (a.num("right") + a.num("end")) / 20.
                }
                if has("firstLine") || has("hanging") {
                    p.indent = (a.num("firstLine") - a.num("hanging")) / 20.
                }
            }
            "tabs" => {
                if let Some(tab) = a.child("tab") {
                    p.tab = tab.num("pos") / 20.
                }
            }
            "shd" => p.fill = rgb(a.attr("fill")),
            _ => {}
        }
    }
}
fn chain<'a>(styles: &HashMap<&str, N<'a>>, id: &str) -> Vec<N<'a>> {
    let mut nodes = Vec::new();
    let mut node = styles.get(id).copied();
    while let Some(style) = node {
        if nodes.len() >= 20 || nodes.contains(&style) {
            break;
        }
        nodes.push(style);
        node = style
            .child("basedOn")
            .and_then(|n| styles.get(n.val()))
            .copied();
    }
    nodes.reverse();
    nodes
}
fn math(n: N, depth: usize) -> String {
    if depth > 32 {
        return String::new();
    }
    if n.name() == "t" {
        return n.text().unwrap_or("").into();
    }
    if n.name().ends_with("Pr") {
        return String::new();
    }
    let content = n.elements().map(|k| math(k, depth + 1)).collect::<String>();
    match n.name() {
        "num" => format!("({content})/"),
        "den" => format!("({content})"),
        "sup" => format!("^({content})"),
        "sub" => format!("_({content})"),
        "rad" => format!("√({content})"),
        "d" => format!("({content})"),
        _ => content,
    }
}
fn crop(n: N) -> [f32; 4] {
    n.desc("srcRect").map_or([0.; 4], |a| {
        ["l", "t", "r", "b"].map(|key| a.num(key) / 100000.)
    })
}
impl Reader<'_> {
    fn picture(&self, n: N, links: &Links, align: Align) -> Option<Image> {
        let id = n
            .desc("blip")
            .map(|n| n.attr("embed"))
            .or_else(|| n.desc("imagedata").map(|n| n.attr("id")))?;
        let key = links.get(id)?;
        let (w, h) = n
            .desc("extent")
            .or_else(|| n.desc("ext"))
            .map_or((0., 0.), |a| (a.num("cx") / 12700., a.num("cy") / 12700.));
        let mut img = Image::new(Source::Part(self.pkg.clone(), key.clone()), w, h);
        img.align = align;
        img.crop = crop(n);
        if let Some(anchor) = n.desc("anchor") {
            let pos = |name: &str| {
                anchor.child(name).map_or(0., |p| {
                    let margin = if p.attr("relativeFrom") == "page" {
                        0.
                    } else {
                        72.
                    };
                    margin
                        + p.child("posOffset")
                            .and_then(|c| c.text())
                            .map_or(0., number)
                            / 12700.
                })
            };
            img.behind = matches!(anchor.attr("behindDoc"), "true" | "1");
            img.anchor = Some((pos("positionH"), pos("positionV")));
        }
        Some(img)
    }
    fn number(&mut self, n: N, p: &mut Paragraph) {
        let Some(id) = n.child("numId").map(|n| n.val()).filter(|v| *v != "0") else {
            return;
        };
        let level = n
            .child("ilvl")
            .map_or(0, |a| (a.num("val") as usize).min(8));
        let Some(&spec) = self.nums.get(&(id, level)) else {
            return;
        };
        if let Some(pr) = spec.child("pPr") {
            props(p, pr)
        }
        let counts = self.counts.entry(id.into()).or_default();
        counts[level] = if counts[level] > 0 {
            counts[level].saturating_add(1)
        } else {
            spec.child("start").map_or(1, |a| a.num("val") as u32)
        };
        counts[level + 1..].fill(0);
        let fmt = spec.child("numFmt").map_or("", |a| a.val());
        let mut text = spec.child("lvlText").map_or("%1.", |a| a.val()).to_string();
        if fmt == "bullet" {
            text = "•".into()
        } else {
            for (i, c) in counts.iter().enumerate().take(level + 1) {
                let value = match fmt {
                    "upperLetter" | "lowerLetter" => char::from(
                        (if fmt == "upperLetter" { b'A' } else { b'a' })
                            + (c.saturating_sub(1) % 26) as u8,
                    )
                    .to_string(),
                    _ => c.to_string(),
                };
                text = text.replace(&format!("%{}", i + 1), &value);
            }
        }
        if p.indent < 0. {
            p.tab = -p.indent
        }
        p.add(&text);
        p.add("\t");
    }
    fn paragraph(&mut self, n: N, links: &Links, depth: usize, out: &mut Vec<Block>) {
        let mut p = self.base.clone();
        let pr = n.child("pPr");
        let name = pr
            .and_then(|pr| pr.child("pStyle"))
            .map_or("Normal", |s| s.val());
        let styles = chain(&self.styles, name);
        let mut num = None;
        for style in styles {
            if let Some(a) = style.child("rPr") {
                font(a, &mut p.base, &self.theme)
            }
            if let Some(a) = style.child("pPr") {
                props(&mut p, a);
                num = a.child("numPr").or(num)
            }
        }
        if let Some(a) = pr {
            num = a.child("numPr").or(num);
            if a.child("pageBreakBefore").is_some_and(enabled) {
                out.push(Block::Page)
            }
        }
        if let Some(a) = num {
            self.number(a, &mut p)
        }
        if let Some(a) = pr {
            props(&mut p, a)
        }
        let mut extras = Vec::new();
        let mut field = false;
        let mut pictured = false;
        let mut page_break = false;
        for run in n
            .descendants()
            .filter(|a| a.is_element() && matches!(a.name(), "r" | "oMath"))
        {
            if run
                .ancestors()
                .skip(1)
                .take_while(|k| *k != n)
                .any(|k| matches!(k.name(), "del" | "moveFrom" | "p" | "oMath" | "Fallback"))
            {
                continue;
            }
            if run.name() == "oMath" {
                p.add(&math(run, 0));
                continue;
            }
            let mut f = p.base.clone();
            if let Some(r) = run.child("rPr") {
                if r.child("vanish").is_some_and(enabled) {
                    continue;
                }
                if let Some(rs) = r.child("rStyle") {
                    for s in chain(&self.styles, rs.val()) {
                        if let Some(pr) = s.child("rPr") {
                            font(pr, &mut f, &self.theme)
                        }
                    }
                }
                font(r, &mut f, &self.theme);
            }
            for item in run.elements() {
                match item.name() {
                    "instrText"
                        if item
                            .text()
                            .is_some_and(|s| s.split_whitespace().next() == Some("PAGE")) =>
                    {
                        p.push("\u{f001}", &f);
                        field = true
                    }
                    "fldChar" if item.attr("fldCharType") == "end" => field = false,
                    "t" if !field => p.push(item.text().unwrap_or(""), &f),
                    "br" if matches!(item.attr("type"), "page" | "column") => {
                        if !p.runs.is_empty() {
                            out.push(p.clone().into());
                            p.runs.clear()
                        }
                        if item.attr("type") == "column" {
                            out.push(Block::Column)
                        } else if !extras.is_empty() {
                            page_break = true
                        } else {
                            out.push(Block::Page)
                        }
                    }
                    "br" | "cr" => p.push("\n", &f),
                    "tab" => p.push("\t", &f),
                    "noBreakHyphen" => p.push("‑", &f),
                    "sym" => p.push("•", &f),
                    "drawing" | "pict" | "object" | "AlternateContent" => {
                        if let Some(img) = self.picture(item, links, p.align) {
                            pictured |= img.anchor.is_none();
                            extras.push(Block::Image(img))
                        }
                        if let Some(boxes) = item.desc("txbxContent") {
                            if let Some(anchor) = item.desc("anchor")
                                && let Some(ext) = anchor.child("extent")
                            {
                                let pos = |axis: &str| {
                                    let pr = anchor.child(axis);
                                    let align = match pr
                                        .and_then(|n| n.child("align"))
                                        .and_then(|a| a.text())
                                    {
                                        Some("center") => Align::Center,
                                        Some("bottom" | "right") => Align::Right,
                                        _ => Align::Left,
                                    };
                                    let offset = pr
                                        .and_then(|n| n.child("posOffset"))
                                        .and_then(|a| a.text())
                                        .map_or(0., number)
                                        / 12700.;
                                    (align, offset)
                                };
                                let (horizontal, x) = pos("positionH");
                                let (vertical, y) = pos("positionV");
                                let area =
                                    Rect::new(x, y, ext.num("cx") / 12700., ext.num("cy") / 12700.);
                                let mut content = vec![];
                                self.blocks(boxes, links, depth + 1, &mut content);
                                extras.push(Block::TextBox {
                                    content,
                                    area,
                                    horizontal,
                                    vertical,
                                });
                            } else {
                                self.blocks(boxes, links, depth + 1, &mut extras)
                            }
                        }
                    }
                    "footnoteReference" => {
                        let id = item.attr("id");
                        let mut mark = f.clone();
                        mark.script = 1;
                        p.push(id, &mark);
                        if let Some(&note) = self.notes.get(id)
                            && depth < 3
                        {
                            let mut content = Vec::new();
                            self.blocks(note, links, depth + 1, &mut content);
                            extras.push(Block::Note(content))
                        }
                    }
                    _ => {}
                }
            }
        }
        if p.runs.is_empty()
            && let Some(f) = pr.and_then(|a| a.child("rPr"))
        {
            font(f, &mut p.base, &self.theme)
        }
        if !pictured || !p.runs.is_empty() {
            out.push(p.into())
        }
        out.extend(extras);
        if page_break {
            out.push(Block::Page)
        }
    }

    fn blocks(&mut self, n: N, links: &Links, depth: usize, out: &mut Vec<Block>) {
        if depth > 12 {
            return;
        }
        for child in n.elements() {
            self.block(child, links, depth, out)
        }
    }
    fn block(&mut self, child: N, links: &Links, depth: usize, out: &mut Vec<Block>) {
        match child.name() {
            "p" => self.paragraph(child, links, depth, out),
            "tbl" => {
                let mut rows: Vec<Row> = Vec::new();
                let style = child
                    .child("tblPr")
                    .and_then(|p| p.child("tblStyle"))
                    .and_then(|n| self.styles.get(n.val()));
                let border = child
                    .child("tblPr")
                    .and_then(|p| p.child("tblBorders"))
                    .or_else(|| style.and_then(|s| s.desc("tblBorders")))
                    .and_then(|b| b.elements().find(|a| a.val() != "nil" && enabled(*a)))
                    .map(|b| {
                        (
                            rgb(b.attr("color")).unwrap_or(0),
                            (b.num("sz") / 8.).max(0.5),
                        )
                    });
                let grid = child
                    .child("tblGrid")
                    .map(|g| g.elements().map(|v| v.num("w")).collect::<Vec<_>>())
                    .unwrap_or_default();
                let mut active = HashMap::<usize, (usize, usize)>::new();
                for tr in child.children_named("tr") {
                    let mut row = Row {
                        height: tr
                            .child("trPr")
                            .and_then(|a| a.child("trHeight"))
                            .map_or(0., |a| a.num("val") / 20.),
                        ..Default::default()
                    };
                    let mut col = 0;
                    for tc in tr.children_named("tc") {
                        let pr = tc.child("tcPr");
                        let get = |name: &str| pr.and_then(|a| a.child(name));
                        let span =
                            get("gridSpan").map_or(1, |n| (n.num("val") as usize).clamp(1, 1024));
                        let width = grid.get(col..col + span).map_or_else(
                            || get("tcW").map_or(1., |c| c.num("w")),
                            |v| v.iter().sum(),
                        );
                        let border = get("tcBorders").map_or(border, |b| {
                            b.elements()
                                .find(|a| a.val() != "nil" && enabled(*a))
                                .map(|a| {
                                    (
                                        rgb(a.attr("color")).unwrap_or(0),
                                        (a.num("sz") / 8.).max(0.5),
                                    )
                                })
                        });
                        let mut cell = Cell {
                            border,
                            width,
                            fill: get("shd").and_then(|v| rgb(v.attr("fill"))),
                            down: 1,
                            ..Default::default()
                        };
                        if let Some(m) = get("vMerge") {
                            if m.val() == "restart" {
                                active.insert(col, (rows.len(), row.cells.len()));
                            } else if let Some(&(i, j)) = active.get(&col) {
                                rows[i].cells[j].down += 1;
                                cell.skip = true;
                            }
                        } else {
                            active.remove(&col);
                        }
                        if !cell.skip {
                            self.blocks(tc, links, depth + 1, &mut cell.content)
                        }
                        row.cells.push(cell);
                        col += span;
                    }
                    rows.push(row);
                }
                out.push(Block::Table(rows));
            }
            "sdt" | "sdtContent" | "ins" | "customXml" => self.blocks(child, links, depth + 1, out),
            _ => {}
        }
    }
    fn section(&mut self, n: N, links: &Links, prev: &Section) -> Section {
        let mut s = prev.clone();
        if let Some(a) = n.child("pgSz") {
            s.size = (a.num("w") / 20., a.num("h") / 20.)
        }
        if let Some(a) = n.child("pgMar") {
            s.margin = ["left", "top", "right", "bottom"].map(|key| (a.num(key) / 20.).abs());
            s.header = a.num("header") / 20.;
            s.footer = a.num("footer") / 20.;
        }
        s.title_page = n.child("titlePg").is_some_and(enabled);
        s.columns = 1;
        if let Some(a) = n.child("cols") {
            s.columns = (a.num("num") as usize).clamp(1, 16);
            s.gap = a.num("space") / 20.
        }
        for a in n.elements().filter(|a| {
            matches!(a.name(), "headerReference" | "footerReference")
                && matches!(a.attr("type"), "default" | "first")
        }) {
            if let Some(key) = links.get(a.attr("id"))
                && let Ok(xml) = self.pkg.xml(key)
                && let Ok(doc) = parse(&xml)
            {
                let blocks = match (a.name() == "headerReference", a.attr("type") == "first") {
                    (true, true) => &mut s.first_head,
                    (true, false) => &mut s.head,
                    (false, true) => &mut s.first_foot,
                    (false, false) => &mut s.foot,
                };
                blocks.clear();
                self.blocks(doc.root_element(), &self.pkg.links(key), 1, blocks);
            }
        }
        s
    }
}
pub(super) fn open(data: &[u8]) -> Result<Box<dyn Document>, Trouble> {
    let pkg = Package::new(data)?;
    let xml = pkg.xml("word/document.xml")?;
    let document = parse(&xml)?;
    let body = document
        .root_element()
        .child("body")
        .ok_or(Trouble::Broken)?;
    let styles = pkg.xml("word/styles.xml").unwrap_or_default();
    let definitions = parse(&styles).ok();
    let numbering = pkg.xml("word/numbering.xml").unwrap_or_default();
    let numbering = parse(&numbering).ok();
    let notes = pkg.xml("word/footnotes.xml").unwrap_or_default();
    let notes = parse(&notes).ok();
    let theme = Theme::read(&pkg, "word/theme/theme1.xml");
    let mut reader = Reader {
        theme,
        pkg: pkg.clone(),
        base: Paragraph::default(),
        styles: HashMap::new(),
        nums: HashMap::new(),
        counts: HashMap::new(),
        notes: HashMap::new(),
    };
    if let Some(styles) = &definitions {
        for n in styles.root_element().elements() {
            if n.name() == "style" {
                reader.styles.insert(n.attr("styleId"), n);
            }
            if n.name() == "docDefaults" {
                if let Some(r) = n.desc("rPr") {
                    font(r, &mut reader.base.base, &reader.theme)
                }
                if let Some(p) = n.desc("pPr") {
                    props(&mut reader.base, p)
                }
            }
        }
    }
    if let Some(nums) = &numbering {
        let root = nums.root_element();
        let specs = root
            .children_named("abstractNum")
            .map(|a| (a.attr("abstractNumId"), a))
            .collect::<HashMap<_, _>>();
        for n in root.children_named("num") {
            if let Some(spec) = n.child("abstractNumId").and_then(|v| specs.get(v.val())) {
                for lvl in spec.children_named("lvl").take(9) {
                    reader
                        .nums
                        .insert((n.attr("numId"), lvl.num("ilvl") as usize), lvl);
                }
            }
        }
    }
    if let Some(notes) = &notes {
        for n in notes.root_element().elements() {
            reader.notes.insert(n.attr("id"), n);
        }
    }
    let links = pkg.links("word/document.xml");
    let mut blocks = vec![];
    let mut first = 0;
    let mut section = Section::default();
    for n in body.elements() {
        if n.name() == "p" {
            reader.paragraph(n, &links, 0, &mut blocks)
        } else if n.name() == "tbl" {
            reader.block(n, &links, 0, &mut blocks)
        } else if !matches!(n.name(), "sectPr" | "del" | "moveFrom") {
            reader.blocks(n, &links, 0, &mut blocks)
        }
        let boundary = if n.name() == "sectPr" {
            Some(n)
        } else {
            n.child("pPr").and_then(|p| p.child("sectPr"))
        };
        if let Some(sect) = boundary {
            section = reader.section(sect, &links, &section);
            let continuous = sect.child("type").is_some_and(|s| s.val() == "continuous");
            blocks.insert(first, Block::Section(Box::new(section.clone()), continuous));
            first = blocks.len();
        }
    }
    Book::open(blocks, Section::default(), true)
}
