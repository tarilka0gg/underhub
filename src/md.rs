//! GitHub's Markdown (and the HTML people put in it) as blocks of a page.

use crate::code;
use crate::doc::*;
use crate::gh::Json as _;
use pulldown_cmark::{Alignment, BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// What short addresses mean here.
#[derive(Clone, Debug, Default)]
pub struct Base {
    /// `owner/repo`
    pub repo: String,
    /// Branch and folder of the file, for relative addresses.
    pub branch: String,
    pub dir: String,
    /// The pictures as GitHub serves them (its proxy; signed for private
    /// ones): from the HTML it makes of the same text.
    pub html: String,
}

/// `:rocket:` and the like, once GitHub's list is here.
pub static EMOJI: OnceLock<HashMap<String, String>> = OnceLock::new();

/// GitHub's list gives a picture's address; the name of the picture is the emoji.
pub fn learn_emoji(v: &Value) {
    let of = |url: &str| -> Option<String> {
        let name = url.split("/unicode/").nth(1)?.split('.').next()?;
        name.split('-').map(|x| u32::from_str_radix(x, 16).ok().and_then(char::from_u32)).collect()
    };
    let map = v.as_object().into_iter().flatten().filter_map(|(k, u)| Some((k.clone(), of(u.as_str()?)?))).collect();
    let _ = EMOJI.set(map);
}

fn emoji(s: &str) -> String {
    let Some(map) = EMOJI.get().filter(|_| s.contains(':')) else { return s.to_string() };
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(':') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find(':').and_then(|j| Some((j, map.get(&after[..j])?))) {
            Some((j, e)) => {
                out.push_str(&crate::text::as_emoji(e));
                rest = &after[j + 1..];
            }
            None => {
                out.push(':');
                rest = after;
            }
        }
    }
    out + rest
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let low = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = low[from..].find(name).map(|i| i + from) {
        let rest = tag[i + name.len()..].trim_start();
        let starts = i == 0 || low.as_bytes()[i - 1].is_ascii_whitespace();
        if let Some(v) = rest.strip_prefix('=').filter(|_| starts) {
            let v = v.trim_start();
            return Some(match v.chars().next() {
                Some(q @ ('"' | '\'')) => v[1..].split(q).next().unwrap_or(""),
                _ => v.split(|c: char| c.is_whitespace() || c == '>').next().unwrap_or(""),
            });
        }
        from = i + name.len();
    }
    None
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&copy;", "©")
        .replace("&amp;", "&")
}

/// The address GitHub gives this picture in its own HTML.
fn served(html: &str, url: &str) -> Option<String> {
    let id = url.rsplit('/').next().filter(|x| x.len() >= 36)?.split('.').next()?;
    html.split("<img").skip(1).filter_map(|t| t.split('>').next()).find_map(|t| {
        let src = attr(t, "src")?;
        (attr(t, "data-canonical-src").is_some_and(|c| unescape(c) == url) || src.contains(id)).then(|| unescape(src))
    })
}

fn served_by_name(html: &str, url: &str) -> Option<String> {
    html.split("<img")
        .skip(1)
        .filter_map(|t| t.split('>').next())
        .find(|t| attr(t, "data-canonical-src").is_some_and(|c| unescape(c) == url))
        .and_then(|t| attr(t, "src"))
        .map(unescape)
}

impl Base {
    pub fn of(repo: &str) -> Base {
        Base { repo: repo.into(), ..Base::default() }
    }

    fn join(&self, rel: &str) -> String {
        let path = if let Some(r) = rel.strip_prefix('/') { r.to_string() } else { format!("{}/{rel}", self.dir) };
        let mut parts: Vec<&str> = Vec::new();
        for p in path.split('/') {
            match p {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                p => parts.push(p),
            }
        }
        parts.join("/")
    }

    fn branch(&self) -> &str {
        if self.branch.is_empty() { "HEAD" } else { &self.branch }
    }

    pub fn link(&self, to: &str) -> String {
        if to.contains("://") || to.starts_with("mailto:") || to.starts_with('#') || self.repo.is_empty() {
            return to.to_string();
        }
        if self.dir.is_empty() && self.branch.is_empty() && to.starts_with('/') {
            return to.to_string();
        }
        let (path, tail) = to.split_at(to.find(['#', '?']).unwrap_or(to.len()));
        format!("/{}/blob/{}/{}{tail}", self.repo, self.branch(), self.join(path))
    }

    /// Where a picture is asked from: `api:` for a file of the repository,
    /// GitHub's own servers, or None: no other server is told what is read.
    pub fn picture(&self, src: &str) -> Option<String> {
        let path = src.split(['?', '#']).next().unwrap_or(src);
        if !src.contains("://") {
            return (!self.repo.is_empty()).then(|| {
                format!("api:repos/{}/contents/{}?ref={}", self.repo, crate::gh::enc_path(&crate::gh::dec(&self.join(path))), crate::gh::enc(self.branch()))
            });
        }
        if let Some(s) = served_by_name(&self.html, src).or_else(|| served(&self.html, src)) {
            return Some(s);
        }
        let host = src.split("://").nth(1)?.split('/').next()?;
        // a file of this repository by its full address
        for lead in [
            format!("https://raw.githubusercontent.com/{}/", self.repo),
            format!("https://github.com/{}/raw/", self.repo),
            format!("https://github.com/{}/blob/", self.repo),
        ] {
            if let Some((branch, file)) =
                path.strip_prefix(&lead).filter(|_| !self.repo.is_empty()).and_then(|r| r.strip_prefix("refs/heads/").unwrap_or(r).split_once('/'))
            {
                return Some(format!("api:repos/{}/contents/{file}?ref={branch}", self.repo));
            }
        }
        (host == "github.com" || host.ends_with(".githubusercontent.com") || host.ends_with(".github.com")).then(|| src.to_string())
    }
}

fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// Bare addresses, @names, #numbers and commits as links.
fn auto(text: &str, repo: &str, look: Look) -> Vec<Span> {
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    let mut before = ' ';
    let link = |s: &str, to: String| Span { text: s.to_string(), look: Look { fg: Some(BLUE), ..look }, link: Some(to.into()) };
    while let Some(ch) = rest.chars().next() {
        let start = !word_char(before) && before != '/';
        let mut hit = None;
        if start && (rest.starts_with("https://") || rest.starts_with("http://") || rest.starts_with("www.")) {
            let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '"' | '`')).unwrap_or(rest.len());
            hit = crate::text::links(&rest[..end])
                .into_iter()
                .next()
                .map(|l| (rest.len().min(rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', '*']).len()), l))
                .map(|(n, l)| {
                    let n = if rest[..n].ends_with(')') && !l.ends_with(')') { n - 1 } else { n };
                    let shown = &rest[..n];
                    (n, short(shown, repo), l)
                });
        } else if start && ch == '@' {
            let n = rest[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '/')).unwrap_or(rest.len() - 1);
            let name = rest[1..=n].trim_end_matches(['-', '/']);
            if !name.is_empty() {
                let to = name.split_once('/').map_or_else(|| format!("/{name}"), |(o, t)| format!("/orgs/{o}/teams/{t}"));
                hit = Some((1 + name.len(), format!("@{name}"), to));
            }
        } else if start && ch == '#' && !repo.is_empty() {
            let n = rest[1..].bytes().take_while(u8::is_ascii_digit).count();
            if n > 0 && !rest[1 + n..].starts_with(word_char) {
                hit = Some((1 + n, rest[..=n].to_string(), format!("/{repo}/issues/{}", &rest[1..=n])));
            }
        } else if start && ch.is_ascii_hexdigit() && !repo.is_empty() {
            let n = rest.bytes().take_while(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b)).count();
            let sha = &rest[..n];
            if (n == 40 || (7..=12).contains(&n) && sha.bytes().any(|b| b.is_ascii_digit()) && sha.bytes().any(|b| b.is_ascii_alphabetic()))
                && !rest[n..].starts_with(word_char)
            {
                hit = Some((n, sha[..7].to_string(), format!("/{repo}/commit/{sha}")));
            }
        }
        if hit.is_none() && start && ch.is_ascii_alphanumeric() {
            // owner/repo#12
            let n = rest.find(|c: char| !(word_char(c) || c == '/' || c == '.')).unwrap_or(rest.len());
            let d = rest[n..].strip_prefix('#').map_or(0, |r| r.bytes().take_while(u8::is_ascii_digit).count());
            if d > 0 && rest[..n].matches('/').count() == 1 {
                hit = Some((n + 1 + d, rest[..n + 1 + d].to_string(), format!("/{}/issues/{}", &rest[..n], &rest[n + 1..n + 1 + d])));
            }
        }
        match hit {
            Some((n, shown, to)) if n > 0 => {
                if !plain.is_empty() {
                    out.push(Span { text: std::mem::take(&mut plain), look, link: None });
                }
                out.push(link(&shown, to));
                before = rest[..n].chars().next_back().unwrap_or(' ');
                rest = &rest[n..];
            }
            _ => {
                plain.push(ch);
                before = ch;
                rest = &rest[ch.len_utf8()..];
            }
        }
    }
    if !plain.is_empty() {
        out.push(Span { text: plain, look, link: None });
    }
    out
}

/// GitHub's addresses are shown short, as the web does.
fn short(url: &str, repo: &str) -> String {
    let Some(r) = url.strip_prefix("https://github.com/") else { return url.to_string() };
    let p: Vec<&str> = r.trim_end_matches('/').split('/').collect();
    match p[..] {
        [o, n, "issues" | "pull" | "discussions", x] if x.bytes().all(|b| b.is_ascii_digit()) => {
            let full = format!("{o}/{n}");
            if full == repo { format!("#{x}") } else { format!("{full}#{x}") }
        }
        [_, _, "commit", sha] if sha.len() >= 7 => sha[..7].to_string(),
        _ => url.to_string(),
    }
}

struct W<'a> {
    d: &'a mut Doc,
    base: &'a Base,
    /// The item text without links belongs to (a comment); None: to nothing.
    owner: Option<usize>,
    spans: Vec<Span>,
    look: Vec<Look>,
    link: Option<Arc<str>>,
    bars: u16,
    /// Lists we are in: the next number, or None for dots.
    lists: Vec<Option<u64>>,
    hang: u16,
    in_code: Option<(String, String)>,
    /// The tables one is in, the inmost last.
    tables: Vec<Table>,
    /// `align` of the HTML tags one is in: whether it says the middle.
    aligned: Vec<(String, bool)>,
    /// What `<picture>` has for a dark page.
    dark: Option<String>,
    skip: bool,
    /// Nothing was put yet, or a gap was: no gap before the next block.
    tight: bool,
    pre: bool,
}

type Around = (Vec<Option<u64>>, u16, u16, Vec<(String, bool)>);

#[derive(Default)]
struct Table {
    align: Vec<Align>,
    rows: Vec<Vec<Cell>>,
    head: bool,
    indent: u16,
    /// The cell being written: where its blocks begin.
    cell: Option<(usize, Cell)>,
    /// Lists, quotes and the like around the table.
    around: Around,
}

impl W<'_> {
    fn look(&self) -> Look {
        self.look.last().copied().unwrap_or_default()
    }

    fn change(&mut self, f: impl FnOnce(&mut Look)) {
        let mut l = self.look();
        f(&mut l);
        self.look.push(l);
    }

    fn back(&mut self) {
        self.look.pop();
    }

    fn indent(&self) -> u16 {
        2 * self.lists.len().saturating_sub(1) as u16
    }

    fn put(&mut self, b: Block) {
        self.d.blocks.push((b, self.owner));
        self.tight = false;
    }

    fn gap(&mut self) {
        if !self.tight {
            self.d.blocks.push((Block::Gap, None));
            self.tight = true;
        }
    }

    /// End of a paragraph: its lines, as something to pick when it has links.
    fn flush(&mut self) {
        let spans = std::mem::take(&mut self.spans);
        if spans.iter().all(|s| s.text.trim().is_empty()) {
            return;
        }
        let mut links: Vec<(String, String)> = Vec::new();
        for s in &spans {
            if let Some(l) = &s.link {
                let to = split_pic(l).map_or(&**l, |p| p.2);
                match links.last_mut() {
                    _ if to.is_empty() => {}
                    Some((had, words)) if had == to => words.push_str(&s.text),
                    _ => links.push((to.to_string(), s.text.clone())),
                }
            }
        }
        let b = Block::Text { spans, indent: self.indent(), hang: self.hang, bars: self.bars, mid: self.aligned.last().is_some_and(|a| a.1) };
        if links.is_empty() {
            return self.put(b);
        }
        let mut item = Item { go: Some(links[0].0.clone()), ..Item::default() };
        if links.len() > 1 {
            item.go = None;
            let menu = links.iter().take(30).map(|(to, words)| act(' ', words.trim(), Do::Go(to.clone()))).collect();
            item.acts.push(act('\n', "links…", Do::Menu(menu)));
        }
        if let Some(o) = self.owner {
            item.acts.extend(self.d.items[o].acts.iter().cloned());
        }
        self.d.item(item);
        self.d.put(b);
        self.tight = false;
    }

    fn text(&mut self, s: &str) {
        if self.skip {
            return;
        }
        if let Some((_, code)) = &mut self.in_code {
            code.push_str(s);
            return;
        }
        let s = &*s.replace('\t', "    ");
        let s = if self.look().bg.is_some() { s.to_string() } else { emoji(s) };
        if let Some(link) = &self.link {
            let look = Look { fg: self.look().fg.or(Some(BLUE)), ..self.look() };
            self.spans.push(Span { text: s, look, link: Some(link.clone()) });
        } else if self.look().bg.is_some() {
            self.spans.push(Span { text: s, look: self.look(), link: None });
        } else {
            let look = self.look();
            self.spans.extend(auto(&s, &self.base.repo, look));
        }
    }

    /// `side`: at the edge, the right one or the left.
    fn picture(&mut self, src: &str, alt: &str, want: Want, side: Option<bool>) {
        if self.skip || src.ends_with("#gh-light-mode-only") {
            return;
        }
        let alt = alt.trim();
        match self.base.picture(src) {
            Some(src) => {
                let pic = pic(&src, alt, want, self.link.as_deref().unwrap_or(""));
                match side {
                    Some(right) => {
                        self.flush();
                        self.put(Block::Float { pic, right });
                        self.tight = true;
                    }
                    None => self.spans.push(pic),
                }
            }
            None => {
                // badges and pictures on other servers: their words
                let words = if alt.is_empty() {
                    src.rsplit('/').next().unwrap_or("picture").split('?').next().unwrap_or("picture").to_string()
                } else {
                    alt.to_string()
                };
                let link = self.link.clone().or_else(|| src.contains("://").then(|| Arc::from(src)));
                if self.spans.last().is_some_and(|s| !s.text.ends_with(' ')) {
                    self.spans.push(t(" "));
                }
                self.spans.push(Span { link, ..grey(format!("[{words}]")) });
            }
        }
    }

    fn html(&mut self, html: &str) {
        let mut rest = html;
        while let Some(i) = rest.find('<') {
            let words = unescape(&rest[..i]);
            self.html_text(&words);
            rest = &rest[i..];
            if let Some(r) = rest.strip_prefix("<!--") {
                rest = r.find("-->").map_or("", |e| &r[e + 3..]);
                continue;
            }
            let Some(end) = rest.find('>') else { return };
            let tag = &rest[1..end];
            rest = &rest[end + 1..];
            let name: String = tag.trim_start_matches('/').chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
            let close = tag.starts_with('/');
            // (a line ends before what is around it changes)
            if matches!(name.as_str(), "p" | "div" | "center" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
                self.flush();
                if close {
                    if let Some(i) = self.aligned.iter().rposition(|a| a.0 == name) {
                        self.aligned.truncate(i);
                    }
                } else {
                    let said = attr(tag, "align").map(|a| a.eq_ignore_ascii_case("center"));
                    let before = self.aligned.last().is_some_and(|a| a.1);
                    self.aligned.push((name.clone(), said.unwrap_or(before || name == "center")));
                }
            }
            match (name.as_str(), close) {
                ("br", _) => self.spans.push(t("\n")),
                ("hr", _) => self.put(Block::Rule),
                ("img", _) => {
                    let n = |k: &str| attr(tag, k).and_then(|w| w.trim().trim_end_matches("px").parse::<f32>().ok()).map(|v| v as u32);
                    let percent = attr(tag, "width").and_then(|w| w.trim().strip_suffix('%')?.parse().ok());
                    let want = Want { width: n("width"), height: n("height"), percent };
                    let (src, alt) = (unescape(attr(tag, "src").unwrap_or("")), unescape(attr(tag, "alt").unwrap_or("")));
                    let src = self.dark.take().filter(|d| self.base.picture(d).is_some()).unwrap_or(src);
                    let side = attr(tag, "align").filter(|a| matches!(*a, "left" | "right") && self.tables.is_empty());
                    self.picture(&src, &alt, want, side.map(|a| a == "right"));
                }
                ("a", false) => self.link = attr(tag, "href").map(|h| self.base.link(&unescape(h)).into()),
                ("a", true) => self.link = None,
                ("b" | "strong" | "summary", false) => {
                    if name == "summary" {
                        self.flush();
                        self.spans.push(grey("▾ "));
                    }
                    self.change(|l| l.bold = true);
                }
                ("i" | "em", false) => self.change(|l| l.italic = true),
                ("code" | "kbd" | "tt", false) => self.change(|l| l.bg = Some([45, 51, 59])),
                ("del" | "s", false) => self.change(|l| l.strike = true),
                ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                    self.flush();
                    self.gap();
                    self.change(|l| l.bold = true);
                }
                ("h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "summary", true) => {
                    self.back();
                    self.flush();
                    self.gap();
                }
                ("b" | "strong" | "i" | "em" | "code" | "kbd" | "tt" | "del" | "s", true) => self.back(),
                ("pre", _) => {
                    self.flush();
                    self.pre = !close;
                }
                ("p" | "div" | "ul" | "ol" | "details" | "blockquote" | "center", _) => {
                    self.flush();
                    self.gap();
                }
                ("table", false) => {
                    self.flush();
                    self.gap();
                    self.open_table(vec![]);
                }
                ("table", true) => {
                    self.close_table();
                    self.gap();
                }
                ("tr", false) if !self.tables.is_empty() => {
                    self.close_cell();
                    self.tables.last_mut().expect("looked at").rows.push(vec![]);
                }
                ("tr", true) => self.close_cell(),
                ("td" | "th", false) if !self.tables.is_empty() => {
                    self.close_cell();
                    let align = match attr(tag, "align").map(str::to_ascii_lowercase).as_deref() {
                        Some("center") => Align::Middle,
                        Some("right") => Align::Right,
                        _ => Align::Left,
                    };
                    let percent = attr(tag, "width").and_then(|w| w.strip_suffix('%')?.trim().parse().ok());
                    self.open_cell(align, percent);
                    if name == "th" {
                        self.tables.last_mut().expect("looked at").head = true;
                        self.change(|l| l.bold = true);
                    }
                }
                ("td" | "th", true) => {
                    if name == "th" {
                        self.back();
                    }
                    self.close_cell();
                }
                ("picture", _) => self.dark = None,
                ("source", _) => {
                    if attr(tag, "media").is_some_and(|m| m.contains("dark")) {
                        self.dark = attr(tag, "srcset").and_then(|s| unescape(s).split([',', ' ']).find(|x| !x.is_empty()).map(str::to_string));
                    }
                }
                ("li", false) => {
                    self.flush();
                    self.spans.push(grey("• "));
                }
                ("script" | "style" | "title", _) => self.skip = !close,
                _ => {}
            }
        }
        self.html_text(&unescape(rest));
    }

    fn html_text(&mut self, s: &str) {
        if self.pre {
            return self.text(s);
        }
        let words = s.split_whitespace().collect::<Vec<_>>().join(" ");
        if words.is_empty() {
            if !s.is_empty() && self.spans.last().is_some_and(|l| !l.text.ends_with(' ')) {
                self.spans.push(t(" "));
            }
            return;
        }
        let (a, z) = (s.starts_with(char::is_whitespace), s.ends_with(char::is_whitespace));
        self.text(&format!("{}{words}{}", if a { " " } else { "" }, if z { " " } else { "" }));
    }

    fn open_table(&mut self, align: Vec<Align>) {
        let indent = self.indent() + 2 * self.bars + self.hang;
        let around = (std::mem::take(&mut self.lists), std::mem::take(&mut self.hang), std::mem::take(&mut self.bars), std::mem::take(&mut self.aligned));
        self.tables.push(Table { align, indent, around, ..Table::default() });
    }

    fn open_cell(&mut self, align: Align, percent: Option<u32>) {
        // (what stands between the cells belongs to none)
        self.spans.clear();
        let from = self.d.blocks.len();
        if let Some(t) = self.tables.last_mut() {
            t.cell = Some((from, Cell { align, percent, ..Cell::default() }));
        }
        self.tight = true;
    }

    fn close_cell(&mut self) {
        let Some((from, mut cell)) = self.tables.last_mut().and_then(|t| t.cell.take()) else { return };
        self.flush();
        self.aligned.clear();
        cell.blocks = self.d.blocks.split_off(from.min(self.d.blocks.len()));
        while cell.blocks.last().is_some_and(|b| matches!(b.0, Block::Gap)) {
            cell.blocks.pop();
        }
        let t = self.tables.last_mut().expect("it had the cell");
        if t.rows.is_empty() {
            t.rows.push(vec![]);
        }
        t.rows.last_mut().expect("just seen to").push(cell);
    }

    fn close_table(&mut self) {
        self.close_cell();
        let Some(mut t) = self.tables.pop() else { return };
        self.spans.clear();
        (self.lists, self.hang, self.bars, self.aligned) = t.around;
        t.rows.retain(|r| r.iter().any(|c| !c.blocks.is_empty()));
        if !t.rows.is_empty() {
            self.put(Block::Grid { rows: t.rows, head: t.head, indent: t.indent });
        }
        self.tight = false;
    }
}

/// `text` at the end of `d`; `owner` is the comment it belongs to.
pub fn markdown(d: &mut Doc, text: &str, base: &Base, owner: Option<usize>) {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES | Options::ENABLE_GFM;
    let mut w = W {
        d,
        base,
        owner,
        spans: vec![],
        look: vec![],
        link: None,
        bars: 0,
        lists: vec![],
        hang: 0,
        in_code: None,
        tables: vec![],
        aligned: vec![],
        dark: None,
        skip: false,
        tight: true,
        pre: false,
    };
    let mut image: Option<(String, String)> = None;
    let mut block = String::new();
    for e in Parser::new_ext(text, opts) {
        if let Some((_, alt)) = &mut image {
            match e {
                Event::Text(s) | Event::Code(s) => alt.push_str(&s),
                Event::End(TagEnd::Image) => {
                    let (src, alt) = image.take().unwrap_or_default();
                    w.picture(&src, &alt, Want::default(), None);
                }
                _ => {}
            }
            continue;
        }
        match e {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    w.flush();
                    w.gap();
                    let big = matches!(level, HeadingLevel::H1 | HeadingLevel::H2);
                    w.change(|l| {
                        l.bold = true;
                        l.under = big;
                    });
                }
                Tag::BlockQuote(kind) => {
                    w.flush();
                    w.bars += 1;
                    if let Some(k) = kind {
                        let (name, color) = match k {
                            BlockQuoteKind::Note => ("Note", BLUE),
                            BlockQuoteKind::Tip => ("Tip", GREEN),
                            BlockQuoteKind::Important => ("Important", PURPLE),
                            BlockQuoteKind::Warning => ("Warning", YELLOW),
                            BlockQuoteKind::Caution => ("Caution", RED),
                        };
                        w.spans.push(c(name, color).bold());
                        w.flush();
                    }
                }
                Tag::CodeBlock(kind) => {
                    w.flush();
                    let lang = match kind {
                        CodeBlockKind::Fenced(l) => l.split([' ', ',']).next().unwrap_or("").to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    w.in_code = Some((lang, String::new()));
                }
                Tag::List(n) => {
                    w.flush();
                    w.lists.push(n);
                }
                Tag::Item => {
                    w.flush();
                    let mark = match w.lists.last_mut() {
                        Some(Some(n)) => {
                            *n += 1;
                            format!("{}. ", *n - 1)
                        }
                        _ => "• ".to_string(),
                    };
                    w.hang = mark.chars().count() as u16;
                    w.spans.push(grey(mark));
                }
                Tag::Table(align) => {
                    w.flush();
                    let align = align.iter().map(|a| match a {
                        Alignment::Center => Align::Middle,
                        Alignment::Right => Align::Right,
                        _ => Align::Left,
                    });
                    w.open_table(align.collect());
                    w.tables.last_mut().expect("just opened").head = true;
                }
                Tag::TableHead => {
                    w.change(|l| l.bold = true);
                    if let Some(t) = w.tables.last_mut() {
                        t.rows.push(vec![]);
                    }
                }
                Tag::TableRow => {
                    if let Some(t) = w.tables.last_mut() {
                        t.rows.push(vec![]);
                    }
                }
                Tag::TableCell => {
                    let align = w.tables.last().and_then(|t| t.align.get(t.rows.last()?.len()).copied()).unwrap_or_default();
                    w.open_cell(align, None);
                }
                Tag::Emphasis => w.change(|l| l.italic = true),
                Tag::Strong => w.change(|l| l.bold = true),
                Tag::Strikethrough => w.change(|l| l.strike = true),
                Tag::Link { dest_url, .. } => w.link = Some(w.base.link(&dest_url).into()),
                Tag::Image { dest_url, .. } => image = Some((dest_url.to_string(), String::new())),
                Tag::FootnoteDefinition(n) => w.spans.push(grey(format!("[{n}] "))),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => {
                    w.flush();
                    if w.lists.is_empty() {
                        w.gap();
                    }
                }
                TagEnd::Heading(_) => {
                    w.back();
                    w.flush();
                    w.gap();
                }
                TagEnd::BlockQuote(_) => {
                    w.flush();
                    w.bars = w.bars.saturating_sub(1);
                    w.gap();
                }
                TagEnd::CodeBlock => {
                    let (lang, text) = w.in_code.take().unwrap_or_default();
                    let indent = w.indent() + 2;
                    for l in code::highlight(&lang, text.trim_end_matches('\n')) {
                        w.put(Block::Raw { gutter: vec![], spans: l, bg: Some([30, 35, 42]), indent });
                    }
                    w.gap();
                }
                TagEnd::List(_) => {
                    w.flush();
                    w.lists.pop();
                    w.hang = if w.lists.is_empty() { 0 } else { 2 };
                    if w.lists.is_empty() {
                        w.gap();
                    }
                }
                TagEnd::Item => w.flush(),
                TagEnd::TableCell => w.close_cell(),
                TagEnd::TableHead => w.back(),
                TagEnd::Table => {
                    w.close_table();
                    w.gap();
                }
                TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => w.back(),
                TagEnd::Link => w.link = None,
                TagEnd::HtmlBlock => {
                    w.html(&std::mem::take(&mut block));
                    w.flush();
                }
                _ => {}
            },
            Event::Text(s) => w.text(&s),
            Event::Code(s) => {
                w.change(|l| l.bg = Some([45, 51, 59]));
                w.text(&s);
                w.back();
            }
            // (a block comes line by line; its tags and comments may go over several)
            Event::Html(s) => block.push_str(&s),
            Event::InlineHtml(s) => w.html(&s),
            Event::SoftBreak => w.spans.push(t(" ")),
            Event::HardBreak => w.spans.push(t("\n")),
            Event::Rule => w.put(Block::Rule),
            Event::TaskListMarker(done) => w.spans.push(if done { c("☑ ", GREEN) } else { grey("☐ ") }),
            Event::FootnoteReference(n) => w.spans.push(grey(format!("[{n}]"))),
            _ => {}
        }
    }
    w.flush();
    while !w.tables.is_empty() {
        w.close_table();
    }
}

/// The body and its HTML of an answer asked for in full.
pub fn body_of(d: &mut Doc, v: &Value, repo: &str, owner: Option<usize>) {
    let base = Base { html: v.s("body_html").into(), ..Base::of(repo) };
    if v.s("body").trim().is_empty() {
        d.blocks.push((Block::Row { left: vec![grey("no description")], right: vec![], indent: 0 }, owner));
    } else {
        markdown(d, v.s("body"), &base, owner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(md: &str, base: &Base) -> (Vec<String>, Doc) {
        let mut d = Doc::new("");
        markdown(&mut d, md, base, None);
        let sp = Space { width: 40, height: 10, cell: (10, 20), shift: 0, fold: false, size: &|_| None };
        let l = layout(&d.blocks, &sp).iter().map(|l| l.spans.iter().map(|s| s.text.as_str()).collect::<String>().trim_end().to_string()).collect();
        (l, d)
    }

    #[test]
    fn lists_tables_and_code() {
        let (l, _) = lines(
            "# Hi\n\n- one\n  - two\n- [x] three\n\n1. a\n2. b\n\n|a|bb|\n|-|-:|\n|1|2|\n\n```rust\nfn x() {}\n```\n> [!NOTE]\n> careful",
            &Base::default(),
        );
        assert_eq!(l[..7], ["Hi", "", "• one", "  • two", "• ☑ three", "", "1. a"]);
        assert!(l.contains(&"a │ bb".to_string()) && l.contains(&"1 │  2".to_string()), "{l:?}");
        assert!(l.contains(&"  fn x() {}".to_string()) && l.contains(&"▎ Note".to_string()) && l.contains(&"▎ careful".to_string()), "{l:?}");
    }

    #[test]
    fn links_open_here() {
        let base = Base { repo: "o/r".into(), branch: "main".into(), dir: "docs".into(), ..Base::default() };
        let (_, d) = lines("[a](../src/x.rs#L3)\n\nsee #12, @ann, o/r#4 and https://github.com/x/y/pull/5.\n\nfixed in 1a2b3c4d", &base);
        assert_eq!(d.items[0].go.as_deref(), Some("/o/r/blob/main/src/x.rs#L3"));
        let Do::Menu(m) = &d.items[1].acts[0].what else { panic!("{:?}", d.items[1]) };
        let to: Vec<String> = m.iter().map(|a| if let Do::Go(g) = &a.what { g.clone() } else { String::new() }).collect();
        assert_eq!(to, ["/o/r/issues/12", "/ann", "/o/r/issues/4", "https://github.com/x/y/pull/5"]);
        assert_eq!(m[3].label, "x/y#5");
        assert_eq!(d.items[2].go.as_deref(), Some("/o/r/commit/1a2b3c4d"));
    }

    #[test]
    fn no_other_server_is_asked_for_pictures() {
        let mut base = Base { repo: "o/r".into(), branch: "main".into(), ..Base::default() };
        assert_eq!(base.picture("docs/a b.png").as_deref(), Some("api:repos/o/r/contents/docs/a%20b.png?ref=main"));
        assert_eq!(base.picture("https://evil.org/x.png"), None);
        assert_eq!(base.picture("https://img.shields.io/x.svg"), None);
        assert_eq!(base.picture("https://raw.githubusercontent.com/o/r/main/x.png").as_deref(), Some("api:repos/o/r/contents/x.png?ref=main"));
        base.html = r#"<img src="https://camo.githubusercontent.com/ab" data-canonical-src="https://evil.org/x.png">"#.into();
        assert_eq!(base.picture("https://evil.org/x.png").as_deref(), Some("https://camo.githubusercontent.com/ab"));
    }

    #[test]
    fn html_people_write() {
        let (l, d) = lines(
            "<p align=\"center\"><b>Bold</b> &amp; <a href=\"https://a.b\">site</a><br>next</p>\n<!-- hidden\nin two lines -->\n<img src=\"https://x.y/z.png\" alt=\"shot\">",
            &Base::default(),
        );
        assert!(l.iter().any(|l| l == "              Bold & site") && l.iter().any(|l| l.trim() == "next") && l.contains(&"[shot]".to_string()), "{l:?}");
        assert!(!l.iter().any(|l| l.contains("hidden")));
        assert_eq!(d.items[0].go.as_deref(), Some("https://a.b"));
    }

    #[test]
    fn pictures_have_their_place() {
        let base = Base { repo: "o/r".into(), branch: "main".into(), ..Base::default() };
        let mut d = Doc::new("");
        let md = "<img src=\"i.svg\" width=\"40\" align=\"right\">\n\n# Name\n\nwords ![b](b.svg) end\n\n<div align=\"center\">\n\n[![w](w.png)](https://a.b)\n\n</div>\n\n<table><tr><td width=\"50%\"><img src=\"w.png\" width=\"100%\"></td><td><b>two</b><br>lines</td></tr></table>";
        markdown(&mut d, md, &base, None);
        let mut asked = Vec::new();
        d.blocks.iter().for_each(|b| pictures(&b.0, &mut |s| asked.push(s.split('?').next().unwrap_or("").rsplit('/').next().unwrap_or("").to_string())));
        assert_eq!(asked, ["i.svg", "b.svg", "w.png", "w.png"]);
        let size = |s: &str| {
            Some(if s.contains("i.svg") {
                (80, 80)
            } else if s.contains("b.svg") {
                (60, 20)
            } else {
                (200, 80)
            })
        };
        let l = layout(&d.blocks, &Space { width: 60, height: 10, cell: (10, 20), shift: 0, fold: false, size: &size });
        let text: Vec<String> = l.iter().map(|l| l.spans.iter().map(|s| s.text.as_str()).collect::<String>().replace('\u{a0}', "_")).collect();
        // at the right, beside the name
        assert!(text[0].starts_with("Name") && text[0].ends_with(" ____"), "{text:#?}");
        assert_eq!((l[0].pics[0].col, l[0].pics[0].rows), (56, 2));
        // a low one in the line of words
        assert_eq!(text[2], "words ______ end");
        // in the middle, and it goes somewhere
        assert_eq!((l[4].pics[0].col, l[4].pics[0].cols, l[4].pics[0].rows), (20, 20, 4));
        assert_eq!(l[4].item.and_then(|i| d.items[i].go.as_deref()), Some("https://a.b"));
        // half of the table, with words beside it
        assert_eq!((l[9].pics[0].col, l[9].pics[0].cols), (0, 28));
        assert!(text[9].contains("│ two") && text[10].contains("│ lines"), "{text:#?}");
    }
}
