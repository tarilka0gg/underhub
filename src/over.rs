//! What opens over a page: menus, forms, questions and the line to go
//! anywhere.

use crate::doc::*;
use crate::gh::enc;
use crate::input::Key;
use crate::text::{Cols as _, Draft};

#[allow(clippy::large_enum_variant)] // (one at a time)
pub enum Over {
    None,
    /// A list of actions; its title.
    Menu {
        title: String,
        acts: Vec<Act>,
        sel: usize,
        before: Vec<(String, Vec<Act>, usize)>,
    },
    Form(Editing),
    /// yes or no; or words to be typed.
    Ask {
        call: Box<Call>,
        typed: Draft,
    },
    Go {
        text: Draft,
        sel: usize,
        found: Vec<(Vec<Span>, String)>,
    },
    /// One of a list, found by typing.
    Choose {
        title: String,
        text: Draft,
        sel: usize,
        /// (value, words); None while on its way.
        all: Option<Vec<(String, String)>>,
        to: String,
        wrong: String,
    },
    /// Search in this page.
    Find(Draft),
    Help,
}

pub struct Editing {
    pub form: Form,
    pub at: usize,
    pub text: Draft,
    /// The chosen line of a list.
    pub sel: usize,
    /// Lists that come from GitHub, by field: None while on their way.
    pub lists: Vec<Option<Vec<(String, String)>>>,
    pub sending: bool,
    /// The one chosen before was taken back with space.
    cleared: bool,
    pub wrong: String,
}

#[allow(clippy::large_enum_variant)] // (one at a time)
pub enum Out {
    Stay,
    Close,
    Do(Do),
    Send(Box<Call>),
    Go(String),
    Editor,
    Find(String),
}

/// What typed words mean: an address, `owner/repo`, `#12` here, `@name`, or a search.
pub fn address(s: &str, repo: &str) -> String {
    let s = s.trim();
    if let Some(r) = crate::pages::route_of(s) {
        return r;
    }
    let name = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if let Some(n) = s.strip_prefix('#').filter(|n| !repo.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
        return format!("/{repo}/issues/{n}");
    }
    if let Some(n) = s.strip_prefix('@').filter(|n| name(n)) {
        return format!("/{n}");
    }
    let (main, number) = s.split_once('#').unwrap_or((s, ""));
    let p: Vec<&str> = main.split('/').collect();
    if p.len() == 2 && name(p[0]) && name(p[1]) {
        if number.is_empty() {
            return format!("/{main}");
        }
        if number.bytes().all(|b| b.is_ascii_digit()) {
            return format!("/{main}/issues/{number}");
        }
    }
    format!("/search?q={}", enc(s))
}

impl Editing {
    pub fn new(form: Form) -> Editing {
        let lists = form.fields.iter().map(|f| match &f.kind {
            Kind::Pick(o) | Kind::Many(o) => Some(o.clone()),
            Kind::From { .. } => None,
            _ => Some(vec![]),
        });
        let mut e = Editing { lists: lists.collect(), form, at: 0, text: Draft::default(), sel: 0, sending: false, cleared: false, wrong: String::new() };
        e.enter(0);
        e
    }

    pub fn many(&self, i: usize) -> bool {
        matches!(self.form.fields[i].kind, Kind::Many(_) | Kind::From { many: true, .. })
    }

    pub fn listed(&self, i: usize) -> bool {
        matches!(self.form.fields[i].kind, Kind::Pick(_) | Kind::Many(_) | Kind::From { .. })
    }

    fn enter(&mut self, i: usize) {
        self.at = i;
        let Some(f) = self.form.fields.get(i) else { return };
        self.text.set(f.value.clone());
        self.sel = self.lists[i].as_ref().and_then(|l| l.iter().position(|x| x.0 == f.value.lines().next().unwrap_or(""))).unwrap_or(0);
    }

    /// The text being typed goes into its field.
    pub fn keep(&mut self) {
        if !self.listed(self.at) && !matches!(self.form.fields[self.at].kind, Kind::Bool) {
            self.form.fields[self.at].value = self.text.to_string();
        }
    }

    pub fn got(&mut self, i: usize, list: Vec<(String, String)>) {
        if let Some(l) = self.lists.get_mut(i) {
            *l = Some(list);
            if i == self.at {
                self.enter(i);
            }
        }
    }

    fn turn(&mut self, i: usize) {
        let Some(v) = self.lists[self.at].as_ref().and_then(|l| l.get(i)).map(|x| x.0.clone()) else { return };
        let many = self.many(self.at);
        let f = &mut self.form.fields[self.at];
        if !many {
            // (the chosen one again: none, where none may be)
            f.value = if f.value == v && !f.must && matches!(f.kind, Kind::From { .. }) { String::new() } else { v };
            self.cleared = f.value.is_empty();
            return;
        }
        let mut have: Vec<&str> = f.value.lines().collect();
        match have.iter().position(|x| *x == v) {
            Some(k) => {
                have.remove(k);
            }
            None => have.push(&v),
        }
        f.value = have.join("\n");
    }

    pub fn key(&mut self, k: &Key) -> Out {
        if self.sending {
            return if *k == Key::Esc { Out::Close } else { Out::Stay };
        }
        self.wrong.clear();
        if self.form.fields.is_empty() {
            return match k {
                Key::Enter | Key::CtrlS | Key::Char('y') => self.send(),
                Key::Esc | Key::Char('n') => Out::Close,
                _ => Out::Stay,
            };
        }
        let n = self.form.fields.len();
        let kind = self.form.fields[self.at].kind.clone();
        let long = matches!(kind, Kind::Long);
        match k {
            Key::Esc => return Out::Close,
            Key::CtrlS => return self.send(),
            Key::Tab | Key::BackTab => {
                self.keep();
                self.enter((self.at + if *k == Key::Tab { 1 } else { n - 1 }) % n);
                return Out::Stay;
            }
            Key::Enter if !long => {
                self.keep();
                // the line it is on is the choice, where nothing was picked with space
                if n == 1 && matches!(kind, Kind::From { many: false, .. }) {
                    let v = self.lists[self.at].as_ref().and_then(|l| l.get(self.sel)).map(|x| x.0.clone());
                    if let Some(v) = v.filter(|_| !self.cleared) {
                        self.form.fields[self.at].value = v;
                    }
                }
                if self.at + 1 == n {
                    return self.send();
                }
                self.enter(self.at + 1);
                return Out::Stay;
            }
            Key::CtrlE if matches!(kind, Kind::Line | Kind::Long) => {
                self.keep();
                return Out::Editor;
            }
            _ => {}
        }
        if self.listed(self.at) {
            let len = self.lists[self.at].as_ref().map_or(0, Vec::len);
            let single = !self.many(self.at);
            match k {
                Key::Up | Key::Left if self.sel > 0 => self.sel -= 1,
                Key::Down | Key::Right if self.sel + 1 < len => self.sel += 1,
                Key::Char(' ') => self.turn(self.sel),
                // a letter goes to the next that starts with it
                Key::Char(c) => {
                    let l = self.lists[self.at].as_deref().unwrap_or(&[]);
                    let hit = (1..=len).map(|d| (self.sel + d) % len.max(1)).find(|i| l[*i].1.to_lowercase().starts_with(&c.to_lowercase().to_string()));
                    self.sel = hit.unwrap_or(self.sel);
                }
                _ => {}
            }
            // one of a fixed few: the line it is on is the choice
            if single && matches!(kind, Kind::Pick(_)) && !matches!(k, Key::Char(' ')) {
                let v = self.lists[self.at].as_ref().and_then(|l| l.get(self.sel)).map(|x| x.0.clone());
                self.form.fields[self.at].value = v.unwrap_or_default();
            }
            return Out::Stay;
        }
        if matches!(kind, Kind::Bool) {
            if matches!(k, Key::Char(' ' | 'y' | 'n') | Key::Left | Key::Right) {
                let on = match k {
                    Key::Char('y') => true,
                    Key::Char('n') => false,
                    _ => self.form.fields[self.at].value != "true",
                };
                self.form.fields[self.at].value = on.to_string();
                self.form.fields[self.at].clear = true;
            }
            return Out::Stay;
        }
        if long {
            match k {
                Key::Enter | Key::NewLine => self.text.insert("\n"),
                Key::Up | Key::Down => self.line(*k == Key::Down),
                _ => type_in(&mut self.text, k),
            }
        } else {
            match k {
                Key::Up | Key::Down => {
                    self.keep();
                    self.enter((self.at + if *k == Key::Down { 1 } else { n - 1 }) % n);
                }
                Key::Paste(s) => self.text.insert(&s.trim_end().replace('\n', " ")),
                _ => type_in(&mut self.text, k),
            }
        }
        Out::Stay
    }

    /// The cursor a line up or down, in its column.
    fn line(&mut self, down: bool) {
        let (text, c) = (self.text.to_string(), self.text.cursor());
        let start = text[..c].rfind('\n').map_or(0, |i| i + 1);
        let col = text[start..c].chars().count();
        let to = if down { text[c..].find('\n').map(|i| c + i + 1) } else { (start > 0).then(|| text[..start - 1].rfind('\n').map_or(0, |i| i + 1)) };
        let Some(to) = to else { return };
        let end = text[to..].find('\n').map_or(text.len(), |i| to + i);
        let at = text[to..end].char_indices().nth(col).map_or(end, |(i, _)| to + i);
        self.text.replace(at, at, "");
    }

    fn send(&mut self) -> Out {
        self.keep();
        if self.form.goes {
            return Out::Go(crate::send::address(&self.form));
        }
        match crate::send::fill(&self.form) {
            Ok(c) if c.method == "PAGE" => Out::Go(c.path),
            Ok(c) => Out::Send(Box::new(c)),
            Err(e) => {
                self.wrong = e;
                Out::Stay
            }
        }
    }
}

/// Those of a list that have the letters typed, in order; the closest first.
pub fn fitting<'a>(all: &'a [(String, String)], typed: &str) -> Vec<&'a (String, String)> {
    let want = typed.trim().to_lowercase();
    let mut hits: Vec<(usize, &(String, String))> = all
        .iter()
        .filter_map(|x| {
            let low = x.1.to_lowercase();
            let name = low.rsplit('/').next().unwrap_or("");
            let mut rest = low.chars();
            let rank = if want.is_empty() {
                0
            } else if name.starts_with(&want) {
                1
            } else if name.contains(&want) {
                2
            } else if low.contains(&want) {
                3
            } else if want.chars().all(|c| rest.any(|r| r == c)) {
                4
            } else {
                return None;
            };
            Some((rank * 10_000 + if want.is_empty() { 0 } else { low.len() }, x))
        })
        .collect();
    hits.sort_by_key(|h| h.0);
    hits.into_iter().take(100).map(|h| h.1).collect()
}

/// A key on a line of text.
pub fn type_in(t: &mut Draft, k: &Key) {
    match k {
        Key::Char(c) => t.insert(&c.to_string()),
        Key::Paste(s) => t.insert(s),
        Key::Backspace => t.backspace(),
        Key::Delete => t.delete(),
        Key::Left => t.left(),
        Key::Right => t.right(),
        Key::WordLeft => t.word_left(),
        Key::WordRight => t.word_right(),
        Key::Home => t.home(),
        Key::End => t.end(),
        Key::CtrlW => t.delete_word(),
        Key::CtrlK => t.delete_to_end(),
        Key::CtrlU => {
            t.take();
        }
        _ => {}
    }
}

/// Text with its cursor, the part of it around the cursor when it is long.
pub fn typed(t: &Draft, w: usize) -> Vec<Span> {
    let (a, z) = t.split_at(t.cursor());
    let mut it = z.chars();
    let on = it.next().map_or(" ".into(), |c| c.to_string());
    let mut a = a.to_string();
    while a.as_str().width() + 2 > w && !a.is_empty() {
        a.remove(0);
    }
    vec![
        crate::doc::t(a),
        Span { text: on, look: Look { fg: Some([20, 20, 20]), bg: Some([201, 209, 217]), ..Look::default() }, link: None },
        crate::doc::t(it.as_str()),
    ]
}

impl Over {
    pub fn menu(title: impl Into<String>, acts: Vec<Act>) -> Over {
        Over::Menu { title: title.into(), acts, sel: 0, before: vec![] }
    }

    pub fn key(&mut self, k: &Key) -> Out {
        match self {
            Over::None => Out::Stay,
            Over::Help => Out::Close,
            Over::Menu { title, acts, sel, before } => {
                let hit = match k {
                    Key::Esc | Key::Left | Key::Backspace => match before.pop() {
                        Some((t, a, s)) => {
                            (*title, *acts, *sel) = (t, a, s);
                            return Out::Stay;
                        }
                        None => return Out::Close,
                    },
                    Key::Up => {
                        *sel = if *sel == 0 { acts.len().saturating_sub(1) } else { *sel - 1 };
                        None
                    }
                    Key::Down => {
                        *sel = if *sel + 1 >= acts.len() { 0 } else { *sel + 1 };
                        None
                    }
                    Key::Enter | Key::Right => Some(*sel),
                    Key::Char(c) => match acts.iter().position(|a| a.key == *c && *c != ' ') {
                        // j and k move when no action has them
                        None if *c == 'j' => {
                            *sel = if *sel + 1 >= acts.len() { 0 } else { *sel + 1 };
                            None
                        }
                        None if *c == 'k' => {
                            *sel = if *sel == 0 { acts.len().saturating_sub(1) } else { *sel - 1 };
                            None
                        }
                        None if matches!(c, '.' | 'q') => return Out::Close,
                        hit => hit,
                    },
                    _ => None,
                };
                match hit.and_then(|i| acts.get(i)).cloned() {
                    Some(Act { what: Do::Menu(m), label, .. }) => {
                        let old = (std::mem::replace(title, label), std::mem::replace(acts, m), std::mem::replace(sel, 0));
                        before.push(old);
                        Out::Stay
                    }
                    Some(a) => Out::Do(a.what),
                    None => Out::Stay,
                }
            }
            Over::Form(e) => e.key(k),
            Over::Ask { call, typed } => match (&call.type_in, k) {
                (_, Key::Esc) => Out::Close,
                (None, Key::Char('y' | 'Y')) => Out::Send(call.clone()),
                (None, Key::Char(_)) => Out::Close,
                (Some(w), Key::Enter) if typed.trim() == w => Out::Send(call.clone()),
                (Some(_), k) => {
                    type_in(typed, k);
                    Out::Stay
                }
                _ => Out::Stay,
            },
            Over::Go { text, sel, found } => match k {
                Key::Esc => Out::Close,
                Key::Up => {
                    *sel = sel.saturating_sub(1);
                    Out::Stay
                }
                Key::Down | Key::Tab => {
                    *sel = (*sel + 1).min(found.len().saturating_sub(1));
                    Out::Stay
                }
                Key::Enter => found.get(*sel).map_or(Out::Close, |f| Out::Go(f.1.clone())),
                k => {
                    type_in(text, k);
                    *sel = 0;
                    Out::Stay
                }
            },
            Over::Choose { text, sel, all, to, .. } => match k {
                Key::Esc => Out::Close,
                Key::Up => {
                    *sel = sel.saturating_sub(1);
                    Out::Stay
                }
                Key::Down | Key::Tab => {
                    *sel = (*sel + 1).min(fitting(all.as_deref().unwrap_or(&[]), text).len().saturating_sub(1));
                    Out::Stay
                }
                Key::Enter => match fitting(all.as_deref().unwrap_or(&[]), text).get(*sel) {
                    // (in a search it is a word of it, else a part of the address)
                    Some((v, _)) => Out::Go(to.replace("{}", &if to.contains('?') { enc(v) } else { crate::gh::enc_path(v) })),
                    None => Out::Stay,
                },
                k => {
                    type_in(text, k);
                    *sel = 0;
                    Out::Stay
                }
            },
            Over::Find(t) => match k {
                Key::Esc => Out::Close,
                Key::Enter => Out::Find(t.to_string()),
                k => {
                    type_in(t, k);
                    Out::Stay
                }
            },
        }
    }

    /// Its lines, `w` columns wide at most, `h` of them.
    pub fn lines(&self, w: usize, h: usize) -> Vec<Vec<Span>> {
        let mut out: Vec<Vec<Span>> = Vec::new();
        let bar = |on: bool| if on { c("▌ ", BLUE) } else { t("  ") };
        match self {
            Over::None => {}
            Over::Help => out = help(),
            Over::Menu { title, acts, sel, .. } => {
                out.push(vec![b(title.clone())]);
                out.push(vec![]);
                let room = h.saturating_sub(3).max(1);
                let from = (sel + 1).saturating_sub(room);
                for (i, a) in acts.iter().enumerate().skip(from).take(room) {
                    let key = match a.key {
                        ' ' => String::new(),
                        '\n' => "↵".into(),
                        k => k.to_string(),
                    };
                    let more = if matches!(&a.what, Do::Menu(_)) && !a.label.ends_with('…') { "…" } else { "" };
                    let label = format!("{}{more}", a.label);
                    out.push(vec![bar(i == *sel), c(format!("{key:<3}"), YELLOW), if i == *sel { b(label) } else { t(label) }]);
                }
            }
            Over::Ask { call, typed: x } => {
                out.push(vec![b(call.ask.clone().unwrap_or_default())]);
                out.push(vec![]);
                match &call.type_in {
                    None => out.push(vec![c("y", YELLOW), t(" yes    "), c("n", YELLOW), t(" no")]),
                    Some(word) => {
                        out.push(vec![grey(format!("type {word} and press enter:"))]);
                        out.push(typed(x, w));
                    }
                }
            }
            Over::Go { text, sel, found } => {
                let mut l = vec![c("/ ", BLUE)];
                l.extend(typed(text, w.saturating_sub(4)));
                out.push(l);
                out.push(vec![]);
                for (i, f) in found.iter().enumerate().take(h.saturating_sub(3)) {
                    let mut l = vec![bar(i == *sel)];
                    l.extend(f.0.iter().cloned());
                    out.push(l);
                }
            }
            Over::Choose { title, text, sel, all, wrong, .. } => {
                let mut l = vec![b(format!("{title}  ")), c(format!("{} ", crate::icon::SEARCH), GREY)];
                l.extend(typed(text, w.saturating_sub(title.len() + 6)));
                out.push(l);
                out.push(vec![]);
                match all {
                    None if wrong.is_empty() => out.push(vec![grey("  asking GitHub…")]),
                    None => out.push(vec![c(format!("  {wrong}"), RED)]),
                    Some(all) => {
                        let hits = fitting(all, text);
                        if hits.is_empty() {
                            out.push(vec![grey("  nothing like that")]);
                        }
                        // (the list does not move while one goes down it: it is short enough)
                        let room = h.saturating_sub(3).max(1);
                        for (i, x) in hits.iter().enumerate().skip((sel + 1).saturating_sub(room)).take(room) {
                            let name = &x.1;
                            let (dir, file) = name.rsplit_once('/').map_or(("", name.as_str()), |(d, f)| (d, f));
                            let dir = if dir.is_empty() { String::new() } else { format!("{dir}/") };
                            out.push(vec![bar(i == *sel), grey(dir), if i == *sel { b(file) } else { t(file) }]);
                        }
                    }
                }
            }
            Over::Find(x) => {
                let mut l = vec![grey("find on this page: ")];
                l.extend(typed(x, w.saturating_sub(20)));
                out.push(l);
            }
            Over::Form(e) => out = e.lines(w, h),
        }
        out.into_iter().map(|l| cut(&l, w)).collect()
    }
}

impl Editing {
    fn lines(&self, w: usize, h: usize) -> Vec<Vec<Span>> {
        let mut out = vec![vec![b(self.form.title.clone())], vec![]];
        let mut here = 0;
        let long = (h.saturating_sub(self.form.fields.len() * 3 + 5)).clamp(4, 24);
        for (i, f) in self.form.fields.iter().enumerate() {
            if f.label.is_empty() {
                continue;
            }
            let on = i == self.at;
            if on {
                here = out.len();
            }
            out.push(vec![
                if on { c("▌ ", BLUE) } else { t("  ") },
                if on { b(f.label.clone()) } else { grey(f.label.clone()) },
                c(if f.must { " *" } else { "" }, RED),
            ]);
            let pad = || t("    ");
            let mut line = |mut l: Vec<Span>| {
                l.insert(0, pad());
                out.push(l);
            };
            match &f.kind {
                Kind::Bool => line(vec![if f.value == "true" { c("[x] yes", GREEN) } else { grey("[ ] no") }]),
                Kind::Line | Kind::Num if on => line(typed(&self.text, w.saturating_sub(6))),
                Kind::Line | Kind::Num => line(vec![t(f.value.clone())]),
                Kind::Long => {
                    let text = if on { self.text.to_string() } else { f.value.clone() };
                    let (cur, mut at) = (self.text.cursor(), 0);
                    let mut all: Vec<Vec<Span>> = Vec::new();
                    let mut cursor = 0;
                    for l in text.split('\n') {
                        if on && (at..=at + l.len()).contains(&cur) {
                            // (this line whole, with the cursor in it)
                            let (x, z) = l.split_at(cur - at);
                            let mut it = z.chars();
                            let c_ = it.next().map_or(" ".into(), |c| c.to_string());
                            let spans = [
                                t(x),
                                Span { text: c_, look: Look { fg: Some([20, 20, 20]), bg: Some([201, 209, 217]), ..Look::default() }, link: None },
                                t(it.as_str()),
                            ];
                            let from = all.len();
                            all.extend(wrap(&spans, w.saturating_sub(6), 0));
                            cursor = from + all[from..].iter().position(|l| l.iter().any(|s| s.look.bg.is_some())).unwrap_or(0);
                        } else {
                            all.extend(wrap(&[t(l)], w.saturating_sub(6), 0));
                        }
                        at += l.len() + 1;
                    }
                    let room = if on { long } else { 3 };
                    let from = if on { (cursor + 1).saturating_sub(room) } else { 0 };
                    let n = all.len();
                    all.into_iter().skip(from).take(room).for_each(&mut line);
                    if n > from + room {
                        line(vec![grey("…")]);
                    }
                }
                _ => match &self.lists[i] {
                    None => line(vec![grey("asking GitHub…")]),
                    Some(l) if !on => {
                        let have: Vec<&str> =
                            l.iter().filter(|x| f.value.lines().any(|v| v == x.0) || !self.many(i) && x.0 == f.value).map(|x| x.1.as_str()).collect();
                        line(vec![if have.is_empty() { grey("none") } else { t(have.join(", ")) }]);
                    }
                    Some(l) => {
                        let room = long.min(12);
                        let from = (self.sel + 1).saturating_sub(room);
                        for (k, x) in l.iter().enumerate().skip(from).take(room) {
                            let has = f.value.lines().any(|v| v == x.0) || !self.many(i) && f.value == x.0;
                            let m = if self.many(i) {
                                if has { "[x] " } else { "[ ] " }
                            } else if has {
                                "● "
                            } else {
                                "○ "
                            };
                            line(vec![
                                if k == self.sel { c("› ", BLUE) } else { t("  ") },
                                if has { c(m, GREEN) } else { grey(m) },
                                if k == self.sel { b(x.1.clone()) } else { t(x.1.clone()) },
                            ]);
                        }
                        if l.is_empty() {
                            line(vec![grey("nothing to choose from")]);
                        }
                    }
                },
            }
        }
        // the field being filled in stays on the screen
        let room = h.saturating_sub(3).max(1);
        if out.len() > room {
            let from = here.saturating_sub(2).min(out.len() - room);
            out = out.split_off(from);
            out.truncate(room);
        }
        out.push(vec![]);
        out.push(if self.sending {
            vec![c("sending…", YELLOW)]
        } else if !self.wrong.is_empty() {
            vec![c(self.wrong.clone(), RED)]
        } else {
            let listed = self.form.fields.get(self.at).is_some_and(|_| self.listed(self.at));
            vec![
                c("ctrl-s", YELLOW),
                t(if self.form.goes { " go   " } else { " send   " }),
                c("tab", YELLOW),
                t(" next   "),
                c(if listed { "space" } else { "ctrl-e" }, YELLOW),
                t(if listed { " choose   " } else { " editor   " }),
                c("esc", YELLOW),
                t(" leave"),
            ]
        });
        out
    }
}

fn help() -> Vec<Vec<Span>> {
    let mut out = vec![vec![b("Keys")], vec![]];
    for (k, w) in [
        ("j k ↑ ↓", "move; space, page keys, g and G go further"),
        ("enter", "open what is chosen"),
        ("esc", "back; ] forward again"),
        ("/", "go anywhere: words, owner/repo, #12, @name, an address"),
        (".", "everything that can be done here; the links of a comment"),
        ("0", "GitHub's menu; 1 - 8 go to its pages at once"),
        ("+", "create something new"),
        ("ctrl-t ctrl-w", "a new tab; close this one"),
        ("ctrl-o", "open what is chosen in a tab in the background"),
        ("< >", "the tab before, after; alt-1 to alt-9 go to one"),
        ("tab", "the page's next part (shift-tab: the one before)"),
        ("} {", "next, previous file, comment or step"),
        ("ctrl-f n N", "find on this page, next, previous"),
        ("← →", "to the menu or the column beside the page and back; moves long lines"),
        ("z", "folds long lines"),
        ("y", "copy the address; o opens it in the browser"),
        ("ctrl-r", "ask GitHub again"),
        ("S", "GitHub's colours, or the terminal's own"),
        (",", "colours, icons, how pictures are drawn"),
        ("q", "leave"),
    ] {
        out.push(vec![c(format!("{k:<14}"), YELLOW), t(w)]);
    }
    out.push(vec![]);
    out.push(vec![grey("The mouse works too: click, wheel, right click: menu, middle: new tab.")]);
    out.push(vec![grey("Letters shown in the . menu also work without opening it.")]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn words_become_addresses() {
        for (s, want) in [
            ("cli/cli", "/cli/cli"),
            ("a/b#12", "/a/b/issues/12"),
            ("@torvalds", "/torvalds"),
            ("#7", "/o/r/issues/7"),
            ("https://github.com/a/b/pull/3", "/a/b/pull/3"),
            ("kitty graphics", "/search?q=kitty%20graphics"),
            ("linux", "/search?q=linux"),
        ] {
            assert_eq!(address(s, "o/r"), want);
        }
    }

    fn typing(e: &mut Editing, s: &str) {
        s.chars().for_each(|c| {
            e.key(&Key::Char(c));
        });
    }

    #[test]
    fn a_form_is_typed_and_sent() {
        let Do::Form(f) = form(
            "T",
            vec![
                field("/t", "Title", Kind::Line).must(),
                field("/b", "Text", Kind::Long),
                field("/x", "On", Kind::Bool).is("false"),
                field("/l", "Labels", Kind::From { path: "p".into(), value: "name", words: "name", many: true }),
            ],
            call("POST", "x", json!({}), ""),
        ) else {
            panic!()
        };
        let mut e = Editing::new(f);
        assert!(matches!(e.key(&Key::CtrlS), Out::Stay) && e.wrong == "Title is needed");
        typing(&mut e, "hi");
        e.key(&Key::Tab);
        typing(&mut e, "ab");
        e.key(&Key::Enter);
        typing(&mut e, "c");
        e.key(&Key::Up);
        typing(&mut e, "X");
        e.key(&Key::Tab);
        e.key(&Key::Char(' '));
        e.key(&Key::Tab);
        e.got(3, vec![("bug".into(), "bug".into()), ("ui".into(), "ui".into())]);
        e.key(&Key::Down);
        e.key(&Key::Char(' '));
        assert!(e.lines(60, 40).iter().any(|l| l.iter().any(|s| s.text == "ui")));
        let Out::Send(c) = e.key(&Key::Enter) else { panic!("not sent") };
        assert_eq!(c.body, json!({"t":"hi","b":"aXb\nc","x":true,"l":["ui"]}));
    }

    #[test]
    fn what_cannot_be_undone_needs_its_name_typed() {
        let mut o = Over::Ask { call: Box::new(call("DELETE", "x", json!(null), "").ask("Sure?").type_in("o/r")), typed: Draft::default() };
        for c in "yo/r".chars() {
            assert!(matches!(o.key(&Key::Char(c)), Out::Stay));
        }
        assert!(matches!(o.key(&Key::Enter), Out::Stay));
        o.key(&Key::Home);
        o.key(&Key::Delete);
        assert!(matches!(o.key(&Key::Enter), Out::Send(_)));
    }

    #[test]
    fn enter_picks_the_line_it_is_on() {
        let make = || {
            let kind = Kind::From { path: "p".into(), value: "v", words: "w", many: false };
            let Do::Form(f) = form("Milestone", vec![field("/m", "Milestone", kind)], call("PATCH", "x", json!({}), "")) else { panic!() };
            let mut e = Editing::new(f);
            e.got(0, vec![("1".into(), "one".into()), ("2".into(), "two".into())]);
            e
        };
        let mut e = make();
        e.key(&Key::Down);
        e.key(&Key::Enter);
        assert_eq!(e.form.fields[0].value, "2");
        // chosen and taken back with space: none
        let mut e = make();
        e.key(&Key::Char(' '));
        e.key(&Key::Char(' '));
        e.key(&Key::Enter);
        assert_eq!(e.form.fields[0].value, "");
    }
}
