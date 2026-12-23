//! SVG pictures (icons, badges, animated banners): drawn with resvg. It moves
//! nothing itself, so a picture that moves is written anew for every moment.

use image::RgbaImage;
use resvg::{tiny_skia, usvg};
use std::collections::HashMap;
use std::sync::OnceLock;
use usvg::roxmltree::{Document, Node};

/// Seconds a picture that never ends is played.
const LONGEST: f64 = 30.0;

pub fn is(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
    head.trim_start_matches('\u{feff}').trim_start().starts_with('<') && head.contains("<svg")
}

fn family(kind: &str) -> Option<String> {
    let o = std::process::Command::new("fc-match").args(["-f", "%{family[0]}", kind]).output().ok()?;
    String::from_utf8(o.stdout).ok().filter(|s| !s.is_empty())
}

/// The computer's fonts and the name of the usual one. Looking through them
/// takes a moment, so only a picture with words asks.
fn fonts() -> &'static (usvg::FontdbResolver, String) {
    static FONTS: OnceLock<(usvg::FontdbResolver, String)> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        if let Some(f) = family("monospace") {
            db.set_monospace_family(f);
        }
        let usual = family("sans-serif").unwrap_or_else(|| "DejaVu Sans".into());
        db.set_sans_serif_family(&usual);
        (usvg::FontdbResolver::new(move || db), usual)
    })
}

fn tree(text: &str) -> Option<usvg::Tree> {
    let mut r = usvg::Resolvers::default();
    // a picture may name files of this computer or other servers: neither is read
    r.image_href.resolve_string = Box::new(|_, _, _| None);
    let mut o = usvg::Options::default();
    if text.contains("<text") {
        let (db, usual) = fonts();
        r.font = db;
        o.font_family.clone_from(usual);
    }
    usvg::Tree::from_str(text, &o, &r).ok()
}

/// The size it has by itself: what its first tag says, if that is enough.
pub fn size(text: &str) -> Option<(u32, u32)> {
    let doc = Document::parse(text).ok()?;
    let says = |n: &str| doc.root_element().attribute(n).map(|v| format!(r#" {n}="{}""#, v.replace(['"', '<', '&'], "")));
    let all = [says("width"), says("height"), says("viewBox")];
    let enough = all[2].is_some() || all[0].is_some() && all[1].is_some();
    let quick = enough.then(|| tree(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg"{}/>"#, all.into_iter().flatten().collect::<String>()))).flatten();
    let s = quick.or_else(|| tree(text))?.size();
    Some((s.width().ceil() as u32, s.height().ceil() as u32))
}

/// The picture; `scale` gets the size it has by itself.
pub fn draw(text: &str, scale: impl Fn(f32, f32) -> f32) -> Option<RgbaImage> {
    let tree = tree(text)?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let k = scale(w, h);
    let px = |v: f32| ((v * k).round() as u32).clamp(1, 4096);
    let mut map = tiny_skia::Pixmap::new(px(w), px(h))?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(px(w) as f32 / w, px(h) as f32 / h), &mut map.as_mut());
    let mut out = Vec::with_capacity(map.data().len());
    for p in map.pixels() {
        let c = p.demultiply();
        out.extend([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    RgbaImage::from_raw(map.width(), map.height(), out)
}

/// What a style sheet hides until its animation shows it is shown.
fn unhide(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("<style") {
        let end = rest[i..].find("</style").map_or(rest.len(), |e| i + e);
        out.push_str(&rest[..i]);
        for (n, part) in rest[i..end].split('{').enumerate() {
            if n > 0 {
                out.push('{');
            }
            match part.split_once('}') {
                Some((rules, after)) if rules.contains("animation") => {
                    let shown = rules.split(';').filter(|r| !r.split_once(':').is_some_and(|(k, v)| k.trim() == "opacity" && v.trim().parse() == Ok(0.0f32)));
                    out.push_str(&shown.collect::<Vec<_>>().join(";"));
                    out.push('}');
                    out.push_str(after);
                }
                _ => out.push_str(part),
            }
        }
        rest = &rest[end..];
    }
    out + rest
}

/// One change of one attribute over time.
struct Change {
    /// Where it is written: over this range, `before` and `after` the value.
    at: std::ops::Range<usize>,
    before: String,
    after: String,
    first: String,
    values: Vec<String>,
    times: Vec<f64>,
    begin: f64,
    /// None: it is set and stays.
    dur: Option<f64>,
    repeat: f64,
    freeze: bool,
    steps: bool,
}

pub struct Moving {
    text: String,
    changes: Vec<Change>,
    /// When everything that ends has ended.
    pub end: f64,
    pub forever: bool,
}

fn clock(s: &str) -> Option<f64> {
    let s = s.trim();
    let n = |x: &str| x.trim().parse::<f64>().ok();
    if let Some(x) = s.strip_suffix("ms") {
        return n(x).map(|v| v / 1000.0);
    }
    if s.contains(':') {
        return s.split(':').try_fold(0.0, |a, x| Some(a * 60.0 + n(x)?));
    }
    n(s.strip_suffix('s').unwrap_or(s)).or_else(|| n(s.strip_suffix("min")?).map(|v| v * 60.0))
}

fn length(n: Node) -> Option<f64> {
    let times = n.attribute("repeatCount").and_then(|r| r.parse::<f64>().ok()).unwrap_or(1.0);
    Some(clock(n.attribute("dur")?)? * times)
}

/// When it begins: at a time, or with or after another one (`a.end+1s`).
fn begin(n: Node, ids: &HashMap<&str, Node>, deep: usize) -> f64 {
    let Some(s) = n.attribute("begin").and_then(|b| b.split(';').next()).map(str::trim) else { return 0.0 };
    if let Some(t) = clock(s) {
        return t;
    }
    for (what, ends) in [(".end", true), (".begin", false)] {
        if let Some((id, more)) = s.split_once(what)
            && deep < 60
            && let Some(o) = ids.get(id.trim())
        {
            let from = begin(*o, ids, deep + 1) + if ends { length(*o).unwrap_or(0.0) } else { 0.0 };
            return from + clock(more.trim().trim_start_matches('+')).unwrap_or(0.0);
        }
    }
    // (on a click: never)
    f64::INFINITY
}

/// Numbers and what is between them.
fn pieces(s: &str) -> (Vec<f64>, Vec<&str>) {
    let (mut numbers, mut words) = (Vec::new(), Vec::new());
    let (b, mut i, mut from) = (s.as_bytes(), 0, 0);
    while i < b.len() {
        let mut j = i + usize::from(matches!(b[i], b'-' | b'+'));
        let digits = j;
        while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.' && !b[digits..j].contains(&b'.')) {
            j += 1;
        }
        match s[i..j].parse::<f64>() {
            Ok(v) if j > digits => {
                words.push(&s[from..i]);
                numbers.push(v);
                (i, from) = (j, j);
            }
            _ => i += 1,
        }
        while !s.is_char_boundary(i) {
            i += 1;
        }
    }
    words.push(&s[from..]);
    (numbers, words)
}

fn between(a: &str, z: &str, k: f64) -> String {
    let ((x, w), (y, v)) = (pieces(a), pieces(z));
    if a.contains('#') || x.is_empty() || x.len() != y.len() || w.len() != v.len() {
        return if k < 1.0 { a.into() } else { z.into() };
    }
    let mut out = w[0].to_string();
    for i in 0..x.len() {
        out += &format!("{:.3}{}", x[i] + (y[i] - x[i]) * k, w[i + 1]);
    }
    out
}

impl Change {
    fn value(&self, t: f64) -> Option<String> {
        let t = t - self.begin;
        if t < 0.0 {
            return None;
        }
        let last = self.values.len() - 1;
        let Some(dur) = self.dur.filter(|d| *d > 0.0) else { return Some(self.values[last].clone()) };
        let turn = t / dur;
        if turn >= self.repeat {
            return self.freeze.then(|| self.values[last].clone());
        }
        let k = turn.fract();
        if self.steps || last == 0 {
            return Some(self.values[((k * (last + 1) as f64) as usize).min(last)].clone());
        }
        let i = (1..last).find(|i| k < self.times[*i]).unwrap_or(last);
        let (a, z) = (self.times[i - 1], self.times[i]);
        Some(between(&self.values[i - 1], &self.values[i], if z > a { ((k - a) / (z - a)).clamp(0.0, 1.0) } else { 1.0 }))
    }
}

impl Moving {
    pub fn new(text: &str) -> Moving {
        let text = unhide(text);
        let mut changes = Vec::new();
        let (mut end, mut forever) = (0.0f64, false);
        if let Ok(doc) = Document::parse(&text) {
            let is = |n: &Node| matches!(n.tag_name().name(), "animate" | "set" | "animateTransform");
            let ids: HashMap<&str, Node> = doc.descendants().filter(is).filter_map(|n| Some((n.attribute("id")?, n))).collect();
            for n in doc.descendants().filter(is) {
                let (Some(on), Some(name)) = (n.parent_element(), n.attribute("attributeName")) else { continue };
                let kind = n.tag_name().name();
                let here = on.attributes().find(|a| a.name() == name);
                let first = here.map_or(String::new(), |a| a.value().to_string());
                let mut values: Vec<String> = match n.attribute("values") {
                    Some(v) => v.split(';').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
                    None => {
                        let from = n.attribute("from").filter(|_| kind != "set").map(str::to_string);
                        let from = from.or_else(|| (kind != "set" && !first.is_empty()).then(|| first.clone()));
                        from.into_iter().chain(n.attribute("to").map(str::to_string)).collect()
                    }
                };
                if kind == "animateTransform" {
                    let how = n.attribute("type").unwrap_or("translate");
                    values.iter_mut().for_each(|v| *v = format!("{how}({v})"));
                }
                let begin = begin(n, &ids, 0);
                if values.is_empty() || !begin.is_finite() {
                    continue;
                }
                let dur = n.attribute("dur").and_then(clock);
                let endless = dur.is_some() && n.attribute("repeatCount") == Some("indefinite");
                let repeat = if endless { f64::INFINITY } else { n.attribute("repeatCount").and_then(|r| r.parse().ok()).unwrap_or(1.0) };
                forever |= endless;
                end = end.max(begin + if endless { 0.0 } else { dur.unwrap_or(0.0) * repeat });
                let last = (values.len() - 1).max(1) as f64;
                let times: Vec<f64> = n.attribute("keyTimes").map_or(vec![], |k| k.split(';').filter_map(|x| x.trim().parse().ok()).collect());
                let times = if times.len() == values.len() { times } else { (0..values.len()).map(|i| i as f64 / last).collect() };
                let (at, before, after) = match here {
                    Some(a) => (a.range(), format!("{name}=\""), "\"".to_string()),
                    None => {
                        let open = on.range().start + 1;
                        let to = text[open..].find(|c: char| c.is_whitespace() || c == '/' || c == '>').map_or(open, |i| open + i);
                        (to..to, format!(" {name}=\""), "\"".to_string())
                    }
                };
                let freeze = kind == "set" && dur.is_none() || n.attribute("fill") == Some("freeze");
                let steps = kind == "set" || n.attribute("calcMode") == Some("discrete");
                changes.push(Change { at, before, after, first, values, times, begin, dur, repeat, freeze, steps });
            }
        }
        Moving { text, changes, end, forever }
    }

    pub fn moves(&self) -> bool {
        self.forever || self.end > 0.0
    }

    /// How long it is played.
    pub fn play(&self) -> f64 {
        if self.forever { self.end.max(LONGEST) } else { self.end }.min(120.0)
    }

    /// The picture as it is after `t` seconds.
    pub fn at(&self, t: f64) -> String {
        // (several on one attribute: the last that began)
        let mut edits: Vec<(&Change, Option<String>, f64)> = Vec::new();
        for c in &self.changes {
            let v = c.value(t);
            let began = if v.is_some() { c.begin } else { f64::NEG_INFINITY };
            match edits.iter_mut().find(|e| e.0.at == c.at && e.0.before == c.before) {
                Some(e) if began >= e.2 && v.is_some() => *e = (c, v, began),
                Some(_) => {}
                None => edits.push((c, v, began)),
            }
        }
        edits.sort_by_key(|e| e.0.at.start);
        let (mut out, mut from) = (String::with_capacity(self.text.len() + 256), 0);
        for (c, v, _) in edits {
            if c.at.start < from || v.is_none() && c.first.is_empty() {
                continue;
            }
            out.push_str(&self.text[from..c.at.start]);
            let v = v.unwrap_or_else(|| c.first.clone());
            out += &format!("{}{}{}", c.before, v.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;"), c.after);
            from = c.at.end;
        }
        out + &self.text[from..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_moves() {
        let m = Moving::new(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="0" height="10" fill="#f00"><animate attributeName="width" from="0" to="20" begin="1s" dur="2s" fill="freeze"/></rect><g opacity="0"><set attributeName="opacity" to="1" begin="4s"/></g><g><animate id="a" attributeName="x" values="1;0;1" dur="1s" begin="4s" repeatCount="indefinite"/></g></svg>"##,
        );
        assert!(m.moves() && m.forever && m.end == 4.0);
        assert!(m.at(0.0).contains(r#"<rect width="0""#) && m.at(0.0).contains(r#"opacity="0""#));
        assert!(m.at(2.0).contains(r#"<rect width="10.000""#));
        assert!(m.at(9.0).contains(r#"<rect width="20""#) && m.at(9.0).contains(r#"opacity="1""#));
        assert!(m.at(4.25).contains(r#"<g x="0.500""#), "{}", m.at(4.25));
        let i = draw(&m.at(9.0), |_, _| 2.0).unwrap();
        assert_eq!((i.dimensions(), size(&m.text).unwrap(), i.get_pixel(39, 19).0), ((40, 20), (20, 10), [255, 0, 0, 255]));
        assert_eq!(draw(&m.at(0.0), |_, _| 1.0).unwrap().get_pixel(5, 5).0[3], 0);
    }

    #[test]
    fn what_a_style_hides_at_first_is_seen() {
        let s = unhide("<svg><style>.a { opacity: 0; animation: x 1s forwards } .b { opacity: 0 }</style><g/></svg>");
        assert!(!s.contains(".a { opacity") && s.contains("animation: x") && s.contains(".b { opacity: 0 }"), "{s}");
    }

    #[test]
    fn no_file_is_read() {
        let file = std::env::temp_dir().join(format!("underhub-svg-{}.png", std::process::id()));
        RgbaImage::from_pixel(4, 4, image::Rgba([255; 4])).save(&file).unwrap();
        let s = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><image width="4" height="4" href="{}"/></svg>"#, file.display());
        let i = draw(&s, |_, _| 1.0).unwrap();
        let _ = std::fs::remove_file(&file);
        assert_eq!(i.get_pixel(1, 1).0[3], 0);
    }
}
