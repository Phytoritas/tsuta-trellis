//! OpenDocument shares its styles and text model between Writer and Impress.
use super::{package::*, *};
use crate::api::{Document, Picture, Trouble};
use roxmltree::Node;
use std::collections::HashMap;
type N<'a> = Node<'a, 'a>;
struct Odf<'a> {
    pkg: Package,
    styles: HashMap<&'a str, N<'a>>,
}
fn attr<'a>(n: N<'a>, key: &str) -> f32 {
    length(n.attr(key))
}
fn rect(n: N) -> Rect {
    Rect::new(
        attr(n, "x"),
        attr(n, "y"),
        attr(n, "width"),
        attr(n, "height"),
    )
}
impl Odf<'_> {
    fn chain<'a>(&'a self, key: &str) -> Vec<N<'a>> {
        let mut chain = Vec::new();
        let mut n = self.styles.get(key);
        while let Some(style) = n {
            if chain.len() > 16 || chain.contains(style) {
                break;
            }
            chain.push(*style);
            n = self.styles.get(style.attr("parent-style-name"));
        }
        chain.reverse();
        chain
    }
    fn style(&self, n: N, p: &mut Paragraph) {
        for s in self.chain(n.attr("style-name")) {
            for elem in s.elements() {
                for a in elem.attributes() {
                    let v = a.value();
                    match a.name() {
                        "font-name" | "font-family" => p.base.family = v.trim_matches('\'').into(),
                        "font-name-asian" | "font-family-asian" => {
                            p.base.east = v.trim_matches('\'').into()
                        }
                        "font-size" if v.ends_with('%') => {
                            p.base.size *= number(v.trim_end_matches('%')) / 100.
                        }
                        "font-size" if length(v) > 0. => p.base.size = length(v),
                        "font-weight" => p.base.bold = v == "bold",
                        "font-style" => p.base.italic = v == "italic",
                        "text-underline-style" => p.base.underline = v != "none",
                        "text-line-through-style" => p.base.strike = v != "none",
                        "color" => p.base.color = rgb(v).unwrap_or(p.base.color),
                        "margin-left" => p.left = length(v),
                        "margin-right" => p.right = length(v),
                        "margin-top" => p.before = length(v),
                        "margin-bottom" => p.after = length(v),
                        "text-indent" => p.indent = length(v),
                        "line-height" if v.ends_with('%') => {
                            p.spacing = number(v.trim_end_matches('%')) / 100.
                        }
                        "line-height" => p.line = length(v),
                        "text-align" => {
                            p.align = match v {
                                "center" => Align::Center,
                                "right" | "end" => Align::Right,
                                "justify" => Align::Justify,
                                _ => Align::Left,
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    fn source(&self, n: N) -> Option<Source> {
        Some(Source::Part(
            self.pkg.clone(),
            resolve("content.xml", n.desc("image")?.attr("href"))?,
        ))
    }
    fn inline(&self, n: N, p: &mut Paragraph, font: &Font, images: &mut Vec<Block>, depth: usize) {
        if depth > 40 {
            return;
        }
        for k in n.children() {
            if k.is_text() {
                p.push(k.text().unwrap_or(""), font);
                continue;
            }
            match k.name() {
                "line-break" => p.push("\n", font),
                "tab" => p.push("\t", font),
                "s" => p.push(&" ".repeat((k.num("c") as usize).clamp(1, 512)), font),
                "page-number" => p.push("\u{f001}", font),
                "frame" => {
                    if let Some(src) = self.source(k) {
                        images.push(Block::Image(Image::new(
                            src,
                            attr(k, "width"),
                            attr(k, "height"),
                        )))
                    }
                }
                "annotation" | "deletion" | "tracked-changes" => {}
                _ => {
                    let mut next = Paragraph::new(font.clone());
                    self.style(k, &mut next);
                    if k.name() == "a" {
                        next.base.underline = true;
                        next.base.color = 0x215ba1
                    }
                    self.inline(k, p, &next.base, images, depth + 1)
                }
            }
        }
    }
    fn content(&self, n: N, base: &Font, depth: usize) -> Vec<Block> {
        if depth > 10 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for child in n.elements() {
            match child.name() {
                "p" | "h" => {
                    let mut p = Paragraph::new(base.clone());
                    if child.name() == "h" {
                        p.base.size *= 1.5;
                        p.base.bold = true;
                        p.after = 8.
                    }
                    self.style(child, &mut p);
                    if self
                        .chain(child.attr("style-name"))
                        .iter()
                        .any(|s| s.elements().any(|a| a.attr("break-before") == "page"))
                    {
                        out.push(Block::Page)
                    }
                    if n.name() == "list-item" {
                        p.left = 12. * depth as f32;
                        p.add("• ")
                    }
                    let mut images = Vec::new();
                    let font = p.base.clone();
                    self.inline(child, &mut p, &font, &mut images, 0);
                    if !p.runs.is_empty() || images.is_empty() {
                        out.push(p.into())
                    }
                    out.extend(images);
                }
                "list" | "list-item" | "section" | "text-box" => {
                    out.extend(self.content(child, base, depth + 1))
                }
                "table" => out.push(Block::Table(self.table(child, base, depth + 1))),
                "frame" => {
                    if let Some(src) = self.source(child) {
                        out.push(Block::Image(Image::new(
                            src,
                            attr(child, "width"),
                            attr(child, "height"),
                        )))
                    }
                }
                _ => {}
            }
        }
        out
    }
    fn table(&self, n: N, base: &Font, depth: usize) -> Vec<Row> {
        let mut rows = Vec::new();
        for row in n
            .descendants()
            .filter(|el| {
                el.name() == "table-row" && el.ancestors().find(|a| a.name() == "table") == Some(n)
            })
            .take(4000)
        {
            let mut cells = Vec::new();
            for c in row.children_named("table-cell").take(128) {
                let fill = self
                    .chain(c.attr("style-name"))
                    .iter()
                    .filter_map(|a| a.child("table-cell-properties"))
                    .find_map(|a| rgb(a.attr("background-color")));
                cells.push(Cell {
                    content: self.content(c, base, depth),
                    width: c.num("number-columns-spanned").max(1.),
                    down: (c.num("number-rows-spanned") as usize).clamp(1, 128),
                    border: Some((0xaaaaaa, 0.5)),
                    fill,
                    skip: false,
                })
            }
            rows.push(Row { cells, height: 0. })
        }
        rows
    }
    fn slide(&self, node: N, page: &mut Page, renderer: &Renderer, depth: usize) {
        if depth > 20 {
            return;
        }
        for frame in node.elements() {
            if node.name() == "master-page" && !frame.attr("class").is_empty() {
                continue;
            }
            if frame.name() == "g" {
                self.slide(frame, page, renderer, depth + 1);
                continue;
            }
            let r = rect(frame);
            let mut pen = Pen::default();
            let mut vertical = "top";
            let mut base = Paragraph::new(Font {
                size: 18.,
                family: "Arial".into(),
                ..Default::default()
            });
            self.style(frame, &mut base);
            for prop in self
                .chain(frame.attr("style-name"))
                .iter()
                .filter_map(|n| n.child("graphic-properties"))
            {
                if prop.attr("fill") == "none" {
                    pen.fill = None
                } else if let Some(c) = rgb(prop.attr("fill-color")) {
                    pen.fill = Some(c)
                }
                if prop.attr("stroke") == "none" {
                    pen.stroke = None
                } else if let Some(c) = rgb(prop.attr("stroke-color")) {
                    pen.stroke = Some((c, attr(prop, "stroke-width").max(0.6)))
                }
                if !prop.attr("textarea-vertical-align").is_empty() {
                    vertical = prop.attr("textarea-vertical-align");
                }
            }
            match frame.name() {
                "line" | "connector" => {
                    let (x, y) = (attr(frame, "x1"), attr(frame, "y1"));
                    let (c, w) = pen.stroke.unwrap_or((0, 1.));
                    page.marks.push(Mark::Line(
                        Rect::new(x, y, attr(frame, "x2") - x, attr(frame, "y2") - y),
                        c,
                        w,
                    ))
                }
                "ellipse" | "circle" => page.marks.push(Mark::Ellipse(r, pen)),
                "frame" | "custom-shape" | "rect" => {
                    page.marks.push(Mark::Rect(r, pen, 0.));
                    if let Some(src) = self.source(frame) {
                        page.marks.push(Mark::Image(r, src, [0.; 4]))
                    }
                    let blocks = self.content(frame, &base.base, 0);
                    let mut area = r.inset(3., 2.);
                    if vertical != "top" {
                        let extra = (area.h - renderer.fixed_height(&blocks, area.w)).max(0.);
                        area.y += if vertical == "middle" {
                            extra * 0.5
                        } else {
                            extra
                        };
                    }
                    renderer.fixed(page, &blocks, area, 0)
                }
                _ => {}
            }
        }
    }
}
struct Impress {
    pkg: Package,
    xml: String,
    styles: String,
    sizes: Vec<(f32, f32)>,
    renderer: Renderer,
}
fn styles<'a>(pkg: Package, root: N<'a>, common: Option<N<'a>>) -> Odf<'a> {
    let mut styles = HashMap::new();
    for source in common.into_iter().chain([root]) {
        for n in source.descendants().filter(|n| n.name() == "style") {
            styles.insert(n.attr("name"), n);
        }
    }
    Odf { pkg, styles }
}
impl Document for Impress {
    fn sizes(&self) -> &[(f32, f32)] {
        &self.sizes
    }
    fn more(&mut self) -> bool {
        false
    }
    fn paper(&self) -> bool {
        true
    }
    fn draw(&mut self, i: usize, width: u32) -> Option<Picture> {
        let doc = parse(&self.xml).ok()?;
        let common = parse(&self.styles).ok();
        let root = doc.root_element();
        let odf = styles(
            self.pkg.clone(),
            root,
            common.as_ref().map(|d| d.root_element()),
        );
        let frame = root.desc("presentation")?.children_named("page").nth(i)?;
        let mut page = Page {
            background: Some(0xffffff),
            ..Default::default()
        };
        if let Some(master) = common.as_ref().and_then(|d| {
            d.descendants().find(|a| {
                a.name() == "master-page" && a.attr("name") == frame.attr("master-page-name")
            })
        }) {
            odf.slide(master, &mut page, &self.renderer, 0)
        }
        odf.slide(frame, &mut page, &self.renderer, 0);
        self.renderer.draw(&page, *self.sizes.get(i)?, width)
    }
    fn text(&mut self, found: &mut dyn FnMut(usize, &str) -> bool) {
        if let Ok(doc) = parse(&self.xml)
            && let Some(root) = doc.root_element().desc("presentation")
        {
            for (i, page) in root.children_named("page").enumerate() {
                let text = page
                    .descendants()
                    .filter(Node::is_text)
                    .filter_map(|n| n.text())
                    .collect::<Vec<_>>()
                    .join(" ");
                if !found(i, &text) {
                    break;
                }
            }
        }
    }
}
pub fn open(bytes: &[u8], slides: bool) -> Result<Box<dyn Document>, Trouble> {
    let pkg = Package::new(bytes)?;
    if pkg
        .xml("META-INF/manifest.xml")
        .is_ok_and(|s| s.contains("encryption-data"))
    {
        return Err(Trouble::Locked);
    }
    let xml = pkg.xml("content.xml")?;
    let shared = pkg.xml("styles.xml").unwrap_or_default();
    let common = parse(&shared).ok();
    let doc = parse(&xml)?;
    let root = doc.root_element();
    let mut s = Section::default();
    if let Some(pr) = common.as_ref().and_then(|d| {
        d.descendants().find(|n| {
            n.name() == "page-layout-properties"
                && attr(*n, "page-width") > 1.
                && attr(*n, "page-height") > 1.
        })
    }) {
        let (w, h) = (attr(pr, "page-width"), attr(pr, "page-height"));
        if w > 1. && h > 1. {
            s.size = (w, h)
        }
        s.margin = ["margin-left", "margin-top", "margin-right", "margin-bottom"]
            .map(|name| attr(pr, name));
    } else if slides {
        s.size = (720., 540.)
    }
    if slides {
        let mut layouts = HashMap::new();
        let mut masters = HashMap::new();
        if let Some(shared) = &common {
            for item in shared.descendants() {
                match item.name() {
                    "master-page" => {
                        masters.insert(item.attr("name"), item.attr("page-layout-name"));
                    }
                    "page-layout" => {
                        if let Some(props) = item.child("page-layout-properties") {
                            let (w, h) = (attr(props, "page-width"), attr(props, "page-height"));
                            if w > 1. && h > 1. {
                                layouts.insert(item.attr("name"), (w, h));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let sizes = root
            .desc("presentation")
            .ok_or(Trouble::Broken)?
            .children_named("page")
            .map(|page| {
                masters
                    .get(page.attr("master-page-name"))
                    .and_then(|key| layouts.get(key))
                    .copied()
                    .unwrap_or(s.size)
            })
            .collect::<Vec<_>>();
        if sizes.is_empty() {
            return Err(Trouble::Broken);
        }
        return Ok(Box::new(Impress {
            pkg,
            xml,
            styles: shared,
            sizes,
            renderer: Renderer::new()?,
        }));
    }
    let parser = styles(pkg, root, common.as_ref().map(|d| d.root_element()));
    let body = root
        .desc("body")
        .and_then(|b| b.child("text"))
        .ok_or(Trouble::Broken)?;
    if let Some(master) = common
        .as_ref()
        .and_then(|d| d.root_element().desc("master-page"))
    {
        for (field, blocks) in [("header", &mut s.head), ("footer", &mut s.foot)] {
            if let Some(node) = master.child(field) {
                *blocks = parser.content(node, &Font::default(), 0)
            }
        }
    }
    Book::open(parser.content(body, &Font::default(), 0), s, true)
}
