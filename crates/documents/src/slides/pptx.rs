use crate::{
    api::{Document, Picture, Trouble},
    flow::{package::*, *},
};
use roxmltree::Node;
type N<'a> = Node<'a, 'a>;
const EMU: f32 = 12700.;
struct Deck {
    pkg: Package,
    paths: Vec<String>,
    sizes: Vec<(f32, f32)>,
    renderer: Renderer,
}
fn relation<'a>(n: N<'a>) -> &'a str {
    n.attributes()
        .find(|a| a.name() == "id" && a.namespace().is_some())
        .map_or("", |a| a.value())
}
pub(super) fn open(bytes: &[u8]) -> Result<Box<dyn Document>, Trouble> {
    let pkg = Package::new(bytes)?;
    let file = "ppt/presentation.xml";
    let links = pkg.links(file);
    let xml = pkg.xml(file)?;
    let doc = parse(&xml)?;
    let root = doc.root_element();
    let size = root.child("sldSz").map_or((720., 540.), |a| {
        (
            (a.num("cx") / EMU).clamp(10., 10000.),
            (a.num("cy") / EMU).clamp(10., 10000.),
        )
    });
    let paths = root
        .child("sldIdLst")
        .ok_or(Trouble::Broken)?
        .children_named("sldId")
        .filter_map(|a| links.get(relation(a)).cloned())
        .take(10_000)
        .collect::<Vec<_>>();
    if paths.is_empty() {
        return Err(Trouble::Broken);
    }
    Ok(Box::new(Deck {
        pkg,
        sizes: vec![size; paths.len()],
        paths,
        renderer: Renderer::new()?,
    }))
}
impl Document for Deck {
    fn sizes(&self) -> &[(f32, f32)] {
        &self.sizes
    }
    fn more(&mut self) -> bool {
        false
    }
    fn paper(&self) -> bool {
        true
    }
    fn draw(&mut self, index: usize, width: u32) -> Option<Picture> {
        self.renderer
            .draw(&self.page(index)?, *self.sizes.get(index)?, width)
    }
    fn text(&mut self, found: &mut dyn FnMut(usize, &str) -> bool) {
        for (i, key) in self.paths.iter().enumerate() {
            if let Ok(xml) = self.pkg.xml(key)
                && let Ok(doc) = parse(&xml)
            {
                let mut words = String::new();
                for e in doc.descendants().filter(Node::is_element) {
                    match e.name() {
                        "t" => words.push_str(e.text().unwrap_or("")),
                        "p" | "br" if !words.is_empty() => words.push('\n'),
                        _ => {}
                    }
                }
                if !found(i, &words) {
                    break;
                }
            }
        }
    }
}
fn linked<'a>(links: &'a Links, folder: &str) -> &'a str {
    links
        .values()
        .find(|v| v.starts_with(folder))
        .map_or("", String::as_str)
}
impl Deck {
    fn page(&self, index: usize) -> Option<Page> {
        let key = self.paths.get(index)?;
        let xml = self.pkg.xml(key).ok()?;
        let doc = parse(&xml).ok()?;
        let slide = doc.root_element();
        let links = self.pkg.links(key);
        let layout_key = linked(&links, "ppt/slideLayouts/");
        let layout_xml = self.pkg.xml(layout_key).unwrap_or_default();
        let layout_doc = parse(&layout_xml).ok();
        let layout = layout_doc.as_ref().map(|d| d.root_element());
        let layout_links = self.pkg.links(layout_key);
        let master_key = linked(&layout_links, "ppt/slideMasters/");
        let master_links = self.pkg.links(master_key);
        let master_xml = self.pkg.xml(master_key).unwrap_or_default();
        let master_doc = parse(&master_xml).ok();
        let master = master_doc.as_ref().map(|d| d.root_element());
        let theme = Theme::read(&self.pkg, linked(&master_links, "ppt/theme/"));
        let mut scene = Scene {
            page: Page {
                background: Some(0xffffff),
                ..Default::default()
            },
            theme,
            deck: self,
            master,
            layout,
        };
        let (w, h) = self.sizes[index];
        let layers = [
            (master, &master_links),
            (layout, &layout_links),
            (Some(slide), &links),
        ];
        for (root, rels) in layers.iter().rev() {
            if let Some(bg) = root
                .and_then(|n| n.child("cSld"))
                .and_then(|n| n.child("bg"))
            {
                if let Some(c) = scene.tint(bg) {
                    scene.page.background = Some(c)
                }
                scene.picture(bg, rels, Rect::new(0., 0., w, h));
                break;
            }
        }
        for (i, (root, rels)) in layers.into_iter().enumerate() {
            if i == 0
                && (slide.attr("showMasterSp") == "0"
                    || layout.is_some_and(|n| n.attr("showMasterSp") == "0"))
            {
                continue;
            }
            if let Some(tree) = root.and_then(|n| n.desc("spTree")) {
                scene.shapes(
                    tree,
                    rels,
                    Mapping {
                        x: 0.,
                        y: 0.,
                        sx: 1.,
                        sy: 1.,
                    },
                    i != 2,
                    0,
                )
            }
        }
        Some(scene.page)
    }
}
#[derive(Clone, Copy)]
struct Mapping {
    x: f32,
    y: f32,
    sx: f32,
    sy: f32,
}
impl Mapping {
    fn rect(self, n: N) -> Option<Rect> {
        let off = n.child("off")?;
        let ext = n.child("ext")?;
        Some(Rect::new(
            self.x + self.sx * off.num("x") / EMU,
            self.y + self.sy * off.num("y") / EMU,
            self.sx * ext.num("cx") / EMU,
            self.sy * ext.num("cy") / EMU,
        ))
    }
    fn group(self, n: N, r: Rect) -> Option<Self> {
        let off = n.child("chOff")?;
        let ext = n.child("chExt")?;
        let sx = if ext.num("cx") > 0. {
            (r.w * EMU / ext.num("cx")).clamp(0.001, 1000.)
        } else {
            self.sx
        };
        let sy = if ext.num("cy") > 0. {
            (r.h * EMU / ext.num("cy")).clamp(0.001, 1000.)
        } else {
            self.sy
        };
        Some(Self {
            x: r.x - sx * off.num("x") / EMU,
            y: r.y - sy * off.num("y") / EMU,
            sx,
            sy,
        })
    }
}
struct Scene<'a> {
    page: Page,
    theme: Theme,
    deck: &'a Deck,
    master: Option<N<'a>>,
    layout: Option<N<'a>>,
}

fn placeholder<'a>(parent: Option<N<'a>>, ph: N) -> Option<N<'a>> {
    let tree = parent?.desc("spTree")?;
    let mut same = None;
    for sp in tree.children_named("sp") {
        let Some(k) = sp.desc("ph") else { continue };
        if !ph.attr("idx").is_empty() && k.attr("idx") == ph.attr("idx") {
            return Some(sp);
        }
        if !ph.attr("type").is_empty() && k.attr("type") == ph.attr("type") {
            same = Some(sp)
        }
    }
    same
}
fn transform(sp: N) -> Option<N> {
    sp.child("xfrm").or_else(|| {
        sp.child("spPr")
            .or_else(|| sp.child("grpSpPr"))?
            .child("xfrm")
    })
}
impl Scene<'_> {
    fn tint(&self, n: N) -> Option<u32> {
        let c = n
            .descendants()
            .find(|a| matches!(a.name(), "srgbClr" | "sysClr" | "schemeClr" | "prstClr"))?;
        let mut value = match c.name() {
            "srgbClr" => rgb(c.val())?,
            "sysClr" => rgb(c.attr("lastClr"))?,
            "prstClr" => match c.val() {
                "white" => 0xffffff,
                "red" => 0xff0000,
                "blue" => 0x0000ff,
                _ => 0,
            },
            _ => self.theme.get(c.val())?,
        };
        for effect in c.elements() {
            let amount = effect.num("val") / 100000.;
            let mut out = 0u32;
            for shift in [0, 8, 16] {
                let ch = ((value >> shift) & 255u32) as f32;
                let adjusted = match effect.name() {
                    "lumMod" | "shade" => ch * amount,
                    "lumOff" => ch + 255. * amount,
                    "tint" => 255. - (255. - ch) * amount,
                    _ => ch,
                };
                out |= (adjusted.clamp(0., 255.) as u32) << shift;
            }
            value = out
        }
        Some(value)
    }
    fn picture(&mut self, n: N, links: &Links, r: Rect) -> bool {
        let Some(key) = n.desc("blip").and_then(|a| links.get(a.attr("embed"))) else {
            return false;
        };
        let crop = n.desc("srcRect").map_or([0.; 4], |a| {
            ["l", "t", "r", "b"].map(|k| a.num(k) / 100000.)
        });
        self.page.marks.push(Mark::Image(
            r,
            Source::Part(self.deck.pkg.clone(), key.clone()),
            crop,
        ));
        true
    }
    fn shapes(&mut self, root: N, links: &Links, map: Mapping, inherited: bool, depth: usize) {
        if depth > 24 {
            return;
        }
        for sp in root.elements() {
            if !matches!(sp.name(), "pic" | "sp" | "cxnSp" | "grpSp" | "graphicFrame")
                || sp.desc("cNvPr").is_some_and(|n| n.attr("hidden") == "1")
            {
                continue;
            }
            let ph = sp.desc("ph");
            if inherited && ph.is_some() {
                continue;
            }
            let layout = ph.and_then(|p| placeholder(self.layout, p));
            let master = layout
                .and_then(|s| s.desc("ph"))
                .or(ph)
                .and_then(|p| placeholder(self.master, p));
            let Some(xf) = transform(sp)
                .or_else(|| layout.and_then(transform))
                .or_else(|| master.and_then(transform))
            else {
                continue;
            };
            let Some(r) = map.rect(xf) else { continue };
            if sp.name() == "grpSp" {
                self.shapes(
                    sp,
                    links,
                    map.group(xf, r).unwrap_or(map),
                    inherited,
                    depth + 1,
                );
                continue;
            }
            let angle = xf.num("rot") / 60000.;
            if angle != 0. {
                self.page.marks.push(Mark::Rotate(r, angle))
            }
            if let Some(tbl) = sp.desc("tbl") {
                self.table(tbl, r)
            } else if let Some(chart) = sp.desc("chart").and_then(|a| links.get(a.attr("id"))) {
                if !self.chart(chart, r) {
                    self.picture(sp, links, r);
                }
            } else {
                self.geometry(sp, xf, r);
                self.picture(sp, links, r);
                if let Some(body) = sp.child("txBody") {
                    self.text_box(body, r, layout, master, ph.map_or("", |n| n.attr("type")))
                }
            }
            if angle != 0. {
                self.page.marks.push(Mark::Reset)
            }
        }
    }
    fn geometry(&mut self, sp: N, xf: N, r: Rect) {
        let Some(pr) = sp.child("spPr") else { return };
        let style = sp.child("style");
        let reference = |key: &str| {
            style
                .and_then(|s| s.child(key))
                .filter(|a| a.num("idx") > 0.)
                .and_then(|a| self.tint(a))
        };
        let fill = if pr.child("noFill").is_some() {
            None
        } else {
            pr.child("solidFill")
                .or_else(|| pr.child("gradFill"))
                .and_then(|n| self.tint(n))
                .or_else(|| reference("fillRef"))
        };
        let ln = pr.child("ln");
        let stroke = if ln.is_some_and(|a| a.child("noFill").is_some()) {
            None
        } else {
            ln.and_then(|n| self.tint(n))
                .or_else(|| reference("lnRef"))
                .map(|c| (c, ln.map_or(1., |v| (v.num("w") / EMU).max(0.5))))
        };
        if stroke.is_none() && fill.is_none() {
            return;
        }
        let pen = Pen { fill, stroke };
        let kind = pr.child("prstGeom").map_or("", |a| a.attr("prst"));
        let poly = |coords: &[(f32, f32)]| {
            Mark::Polygon(
                coords
                    .iter()
                    .map(|(x, y)| (r.x + x * r.w, r.y + y * r.h))
                    .collect(),
                pen,
            )
        };
        let mark = match kind {
            "line" | "straightConnector1" | "bentConnector2" | "bentConnector3" => {
                let mut line = r;
                if xf.attr("flipH") == "1" {
                    line.x += line.w;
                    line.w *= -1.
                }
                if xf.attr("flipV") == "1" {
                    line.y += line.h;
                    line.h *= -1.
                }
                let (c, w) = stroke.unwrap_or((0, 1.));
                Mark::Line(line, c, w)
            }
            "ellipse" | "arc" => Mark::Ellipse(r, pen),
            "triangle" => poly(&[(0.5, 0.), (1., 1.), (0., 1.)]),
            "diamond" => poly(&[(0.5, 0.), (1., 0.5), (0.5, 1.), (0., 0.5)]),
            "rightArrow" => poly(&[
                (0., 0.28),
                (0.65, 0.28),
                (0.65, 0.),
                (1., 0.5),
                (0.65, 1.),
                (0.65, 0.72),
                (0., 0.72),
            ]),
            "roundRect" => Mark::Rect(r, pen, 0.13 * r.w.min(r.h)),
            _ => Mark::Rect(r, pen, 0.),
        };
        self.page.marks.push(mark)
    }

    fn run(&self, n: N, font: &mut Font) {
        if n.num("sz") > 0. {
            font.size = n.num("sz") / 100.
        }
        if !n.attr("b").is_empty() {
            font.bold = matches!(n.attr("b"), "1" | "true")
        }
        if !n.attr("i").is_empty() {
            font.italic = matches!(n.attr("i"), "1" | "true")
        }
        if !n.attr("u").is_empty() {
            font.underline = n.attr("u") != "none"
        }
        if !n.attr("strike").is_empty() {
            font.strike = n.attr("strike") != "noStrike"
        }
        if let Some(c) = n.child("solidFill").and_then(|c| self.tint(c)) {
            font.color = c
        }
        if let Some(c) = n.child("highlight").and_then(|c| self.tint(c)) {
            font.highlight = Some(c)
        }
        if let Some(a) = n.child("latin") {
            font.family = match a.attr("typeface") {
                "+mj-lt" => self.theme.major.clone(),
                "+mn-lt" => self.theme.minor.clone(),
                s if s.is_empty() || s.starts_with('+') => self.theme.east.clone(),
                s => s.into(),
            }
        }
        if let Some(a) = n.child("ea") {
            font.east = match a.attr("typeface") {
                s if s.is_empty() || s.starts_with('+') => self.theme.east.clone(),
                s => s.into(),
            }
        }
        if n.num("baseline") != 0. {
            font.script = n.num("baseline").signum() as i8
        }
    }
    fn para(&self, n: N, p: &mut Paragraph, bullet: &mut String) {
        if let Some(r) = n.child("defRPr") {
            self.run(r, &mut p.base)
        }
        if !n.attr("algn").is_empty() {
            p.align = match n.attr("algn") {
                "ctr" => Align::Center,
                "r" => Align::Right,
                "just" => Align::Justify,
                _ => Align::Left,
            }
        }
        if !n.attr("marL").is_empty() {
            p.left = n.num("marL") / EMU
        }
        if !n.attr("indent").is_empty() {
            p.indent = n.num("indent") / EMU
        }
        for item in n.elements() {
            let spacing = || {
                item.child("spcPts").map_or_else(
                    || {
                        item.child("spcPct")
                            .map_or(0., |a| a.num("val") * p.base.size / 100000.)
                    },
                    |a| a.num("val") / 100.,
                )
            };
            match item.name() {
                "spcBef" => p.before = spacing(),
                "spcAft" => p.after = spacing(),
                "lnSpc" => {
                    if let Some(a) = item.child("spcPct") {
                        p.spacing = a.num("val") / 100000.
                    } else {
                        p.line = spacing()
                    }
                }
                "buChar" => *bullet = item.attr("char").into(),
                "buAutoNum" => *bullet = "#".into(),
                "buNone" => bullet.clear(),
                _ => {}
            }
        }
    }
    fn text_box(&mut self, body: N, r: Rect, layout: Option<N>, master: Option<N>, role: &str) {
        let title = matches!(role, "title" | "ctrTitle");
        let inherited = [
            master.and_then(|m| m.child("txBody")),
            layout.and_then(|l| l.child("txBody")),
            Some(body),
        ];
        let mut margin = [7.2, 3.6, 7.2, 3.6];
        let mut centered = title;
        let mut bottom = false;
        let mut wrap = true;
        let mut scale = 1.;
        let mut shrink = false;
        for tx in inherited.into_iter().flatten() {
            if let Some(pr) = tx.child("bodyPr") {
                for (i, k) in ["lIns", "tIns", "rIns", "bIns"].iter().enumerate() {
                    if !pr.attr(k).is_empty() {
                        margin[i] = pr.num(k) / EMU
                    }
                }
                if !pr.attr("anchor").is_empty() {
                    centered = pr.attr("anchor") == "ctr";
                    bottom = pr.attr("anchor") == "b"
                }
                if !pr.attr("wrap").is_empty() {
                    wrap = pr.attr("wrap") != "none"
                }
                if let Some(a) = pr.child("normAutofit") {
                    shrink = true;
                    if a.num("fontScale") > 0. {
                        scale = a.num("fontScale") / 100000.
                    }
                }
            }
        }
        let [l, t, right, b] = margin;
        let (w, h) = ((r.w - l - right).max(1.), (r.h - t - b).max(1.));
        let mut paras = Vec::new();
        for (i, n) in body.children_named("p").enumerate() {
            let level = n
                .child("pPr")
                .map_or(1, |p| 1 + (p.num("lvl") as usize).min(8));
            let key = format!("lvl{level}pPr");
            let style = if title {
                "titleStyle"
            } else if matches!(role, "body" | "subTitle" | "obj") {
                "bodyStyle"
            } else {
                "otherStyle"
            };
            let mut p = Paragraph::new(Font {
                family: self.theme.minor.clone(),
                east: self.theme.east.clone(),
                size: if title { 36. } else { 18. },
                ..Default::default()
            });
            let mut bullet = String::new();
            if let Some(a) = self
                .master
                .and_then(|m| m.desc(style))
                .and_then(|n| n.child(&key))
            {
                self.para(a, &mut p, &mut bullet)
            }
            for parent in inherited.into_iter().flatten() {
                if let Some(a) = parent.child("lstStyle").and_then(|list| list.child(&key)) {
                    self.para(a, &mut p, &mut bullet)
                }
            }
            if let Some(pr) = n.child("pPr") {
                self.para(pr, &mut p, &mut bullet)
            }
            if i == 0 {
                p.before = 0.
            }
            p.wrap = wrap;
            if !bullet.is_empty() {
                if bullet == "#" {
                    bullet = format!("{}.", i + 1)
                }
                p.add(&bullet);
                p.add(" ");
            }
            for run in n.elements() {
                match run.name() {
                    "r" | "fld" => {
                        let mut f = p.base.clone();
                        if let Some(pr) = run.child("rPr") {
                            self.run(pr, &mut f)
                        }
                        if let Some(s) = run.child("t").and_then(|t| t.text()) {
                            p.push(s, &f)
                        }
                    }
                    "br" => p.add("\n"),
                    _ => {}
                }
            }
            if !p.runs.is_empty() {
                p.base = p.runs[0].1.clone()
            } else if let Some(pr) = n.child("endParaRPr") {
                self.run(pr, &mut p.base)
            }
            paras.push(p);
        }
        let renderer = &self.deck.renderer;
        let make = |factor: f32| {
            paras
                .iter()
                .map(|orig| {
                    let mut p = orig.clone();
                    p.base.size *= factor;
                    for (_, f) in &mut p.runs {
                        f.size *= factor
                    }
                    Block::P(p)
                })
                .collect::<Vec<_>>()
        };
        let mut blocks = make(scale);
        let mut total = renderer.fixed_height(&blocks, w);
        if shrink && total > h + 1. && h >= 10. {
            blocks = make(scale * (h / total).max(0.6));
            total = renderer.fixed_height(&blocks, w);
        }
        let y = r.y
            + t
            + if centered {
                (h - total) * 0.5
            } else if bottom {
                h - total
            } else {
                0.
            };
        renderer.fixed(&mut self.page, &blocks, Rect::new(r.x + l, y, w, h), 0);
    }
    fn table(&mut self, table: N, r: Rect) {
        let columns = table
            .child("tblGrid")
            .map(|g| g.elements().map(|a| a.num("w")).collect::<Vec<_>>())
            .unwrap_or_default();
        let total = columns.iter().sum::<f32>().max(1.);
        let heights = table
            .children_named("tr")
            .map(|n| n.num("h"))
            .collect::<Vec<_>>();
        let rows = heights.iter().sum::<f32>().max(1.);
        let mut y = r.y;
        for (i, tr) in table.children_named("tr").enumerate() {
            let mut x = r.x;
            for (j, cell) in tr.children_named("tc").enumerate() {
                let w = r.w * columns.get(j).copied().unwrap_or(1.) / total;
                if cell.attr("hMerge") != "1" && cell.attr("vMerge") != "1" {
                    let span = |v: &[f32], from: usize, n: f32| {
                        v.iter().skip(from).take((n as usize).max(1)).sum::<f32>()
                    };
                    let area = Rect::new(
                        x,
                        y,
                        r.w * span(&columns, j, cell.num("gridSpan")) / total,
                        r.h * span(&heights, i, cell.num("rowSpan")) / rows,
                    );
                    let fill = cell
                        .child("tcPr")
                        .and_then(|n| n.child("solidFill"))
                        .and_then(|s| self.tint(s));
                    self.page.marks.push(Mark::Rect(
                        area,
                        Pen {
                            fill,
                            stroke: Some((0x989898, 0.5)),
                        },
                        0.,
                    ));
                    if let Some(body) = cell.child("txBody") {
                        self.text_box(body, area, None, None, "")
                    }
                }
                x += w;
            }
            y += r.h * heights[i] / rows;
        }
    }
    fn chart(&mut self, key: &str, r: Rect) -> bool {
        let Ok(xml) = self.deck.pkg.xml(key) else {
            return false;
        };
        let Ok(doc) = parse(&xml) else { return false };
        let Some(chart) = doc.descendants().find(|n| {
            matches!(
                n.name(),
                "barChart" | "lineChart" | "scatterChart" | "pieChart"
            )
        }) else {
            return false;
        };
        let values = |series: N, key: &str| {
            series
                .child(key)
                .map(|v| {
                    v.descendants()
                        .filter(|p| p.name() == "pt")
                        .filter_map(|p| p.child("v")?.text())
                        .map(number)
                        .take(2000)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };
        let series = chart
            .children_named("ser")
            .take(64)
            .map(|n| {
                (
                    values(
                        n,
                        if chart.name() == "scatterChart" {
                            "yVal"
                        } else {
                            "val"
                        },
                    ),
                    values(n, "xVal"),
                )
            })
            .filter(|(v, _)| !v.is_empty())
            .collect::<Vec<_>>();
        if series.is_empty() {
            return false;
        }
        let bounds = |data: &[f32]| {
            data.iter()
                .fold((0f32, 0f32), |(lo, hi), &v| (lo.min(v), hi.max(v)))
        };
        let (min, max) = bounds(
            &series
                .iter()
                .flat_map(|s| s.0.iter().copied())
                .collect::<Vec<_>>(),
        );
        let plot = r.inset(r.w * 0.08, r.h * 0.1);
        let y = |val: f32| plot.y + plot.h * (max - val) / (max - min).max(f32::EPSILON);
        let color = |index: usize| {
            self.theme
                .get(&format!("accent{}", index % 6 + 1))
                .unwrap_or(0x4472c4)
        };
        if chart.name() != "pieChart" {
            for axis in [
                Rect::new(plot.x, y(0.), plot.w, 0.),
                Rect::new(plot.x, plot.y, 0., plot.h),
            ] {
                self.page.marks.push(Mark::Line(axis, 0x737373, 0.7));
            }
        }
        for (i, (v, xs)) in series.iter().enumerate() {
            let step = plot.w / v.len() as f32;
            let bar = step * 0.78 / series.len() as f32;
            let mut prev = None;
            let (lo, hi) = bounds(xs);
            let total = v.iter().map(|x| x.abs()).sum::<f32>().max(f32::EPSILON);
            let mut angle = -std::f32::consts::FRAC_PI_2;
            for (j, &val) in v.iter().enumerate() {
                let x = plot.x + step * (j as f32 + 0.5);
                let c = color(i);
                match chart.name() {
                    "barChart" => self.page.box_fill(
                        Rect::new(
                            x - step * 0.39 + i as f32 * bar,
                            y(val.max(0.)),
                            bar,
                            (y(0.) - y(val)).abs(),
                        ),
                        c,
                    ),
                    "pieChart" => {
                        let a = std::f32::consts::TAU * val.abs() / total;
                        let (cx, cy) = (r.x + r.w / 2., r.y + r.h / 2.);
                        let radius = plot.w.min(plot.h) / 2.;
                        let mut points = vec![(cx, cy)];
                        let count = (a * 16.).ceil().max(1.) as usize;
                        for k in 0..=count {
                            let t = angle + a * k as f32 / count as f32;
                            points.push((cx + radius * t.cos(), cy + radius * t.sin()))
                        }
                        self.page.marks.push(Mark::Polygon(
                            points,
                            Pen {
                                fill: Some(color(j)),
                                stroke: None,
                            },
                        ));
                        angle += a;
                    }
                    _ => {
                        let x = xs.get(j).map_or(x, |v| {
                            plot.x + plot.w * (v - lo) / (hi - lo).max(f32::EPSILON)
                        });
                        if let Some((px, py)) = prev
                            && chart.name() == "lineChart"
                        {
                            self.page.marks.push(Mark::Line(
                                Rect::new(px, py, x - px, y(val) - py),
                                c,
                                1.4,
                            ))
                        }
                        self.page.marks.push(Mark::Ellipse(
                            Rect::new(x - 1.8, y(val) - 1.8, 3.6, 3.6),
                            Pen {
                                fill: Some(c),
                                stroke: None,
                            },
                        ));
                        prev = Some((x, y(val)));
                    }
                }
            }
            if chart.name() == "pieChart" {
                break;
            }
        }
        true
    }
}
