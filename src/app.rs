//! The window: pages one after another, what is chosen on them, and the
//! threads that bring them.

use crate::config::{Config, expand};
use crate::doc::*;
use crate::gh::{Client, Fail, Json as _, Res};
use crate::icon;
use crate::input::{Key, Mouse, keys};
use crate::over::{Editing, Out, Over, address};
use crate::pages::{self, route_of, web};
use crate::pics::{Drawn, Key as PicKey, Pics};
use crate::text::{Cols as _, Draft};
use crate::tiles::Tiles;
use serde_json::Value;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use underlay::Style;

/// From the threads.
enum Msg {
    /// A page's first part, from the disk or fresh.
    Page {
        id: u64,
        fresh: bool,
        doc: Res<Doc>,
    },
    More {
        id: u64,
        doc: Res<Doc>,
    },
    /// A change went through, or not.
    Sent {
        id: u64,
        /// From which tab: what follows happens there.
        tab: u64,
        call: Box<Call>,
        form: bool,
        answer: Res<Value>,
    },
    List {
        field: usize,
        form: u64,
        list: Res<Vec<(String, String)>>,
    },
    /// What there is to choose from: (value, words).
    Choices(u64, Res<Vec<(String, String)>>),
    /// Unread in the inbox.
    Inbox(i64),
    /// Names for the line that goes anywhere.
    Known(Vec<String>),
    Say(String, bool),
    Emoji,
}

struct Page {
    id: u64,
    route: String,
    doc: Option<Doc>,
    wrong: String,
    loading: bool,
    more: bool,
    /// More than the first part is here: not loaded again by itself.
    long: bool,
    lines: Vec<Line>,
    /// What stands beside them, and the things to pick in order.
    side: Vec<Line>,
    order: Vec<usize>,
    /// What `lines` were made for.
    laid: Option<(u16, u16, usize, bool, u64)>,
    sel: Option<usize>,
    top: usize,
    shift: usize,
    fold: bool,
    at: Instant,
    /// `#anchor` still to be gone to.
    anchor: String,
}

/// Pages one goes back and forward among. Those of the tab shown are in `App`.
#[derive(Default)]
struct Tab {
    id: u64,
    pages: Vec<Page>,
    here: usize,
    find: String,
}

/// A page loaded before it is asked for.
struct Ahead {
    id: u64,
    route: String,
    doc: Option<Doc>,
    fresh: bool,
    at: Instant,
}

/// A picture on the screen that moves.
struct Mover {
    src: String,
    cols: u16,
    rows: u16,
    style: Style,
    /// Its key without the number of the moment, and that number.
    key: String,
    nth: u64,
    x: u16,
    y: u16,
    skip: u16,
    shown: u16,
}

/// So long one rests on a link before its page is loaded ahead.
const REST: Duration = Duration::from_millis(120);
/// So long such a page is as good as a new one.
const GOOD: Duration = Duration::from_secs(45);

/// A place on the screen the mouse can press.
struct Spot {
    row: u16,
    from: u16,
    to: u16,
    what: Hit,
}

#[derive(Clone)]
enum Hit {
    Go(String),
    Line(usize),
    Over(usize),
    Tab(usize),
    CloseTab(usize),
}

const TOP: [(&str, &str, char); 8] = [
    ("Home", "/", icon::HOME),
    ("Inbox", "/notifications", icon::INBOX),
    ("Repositories", "/repositories", icon::REPO),
    ("Issues", "/issues", icon::ISSUE),
    ("Pull requests", "/pulls", icon::PULL),
    ("Stars", "/stars", icon::STAR),
    ("Explore", "/explore", icon::TELESCOPE),
    ("Gists", "/gists", icon::GIST),
];

/// Where a page's parts stand.
#[derive(Clone, Copy, Debug, Default)]
struct Place {
    x: u16,
    w: u16,
    side_x: u16,
    side_w: u16,
}

pub struct App {
    client: Client,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pages: Vec<Page>,
    /// The page shown; those after it are for going forward.
    here: usize,
    /// All tabs; the one shown is hollow: its pages are above.
    tabs: Vec<Tab>,
    tab: usize,
    ahead: Vec<Ahead>,
    /// Where one would go from here, since when, and whether that was seen to.
    aim: Option<(String, Instant, bool)>,
    next_id: u64,
    over: Over,
    /// Which form is open (answers for another are dropped).
    over_id: u64,
    note: Option<(String, bool, Instant)>,
    find: String,
    unread: i64,
    known: Vec<String>,
    config: Config,
    pics: Pics,
    tiles: Option<Tiles>,
    cell: (u16, u16),
    /// The terminal's own background.
    ground: Rgb,
    /// Changes when a picture came: pages with pictures are laid out again.
    seen: u64,
    /// Something came: soon the memory that took is given back.
    trim: Option<Instant>,
    size: (u16, u16),
    drawn: Vec<String>,
    movers: Vec<Mover>,
    spots: Vec<Spot>,
    dirty: bool,
    quit: bool,
    asked_inbox: Instant,
    focus: bool,
}

impl Page {
    /// Its lines, or those beside it when they are more and move with it.
    fn high(&self) -> usize {
        let side = if self.doc.as_ref().is_some_and(|d| d.side_left) { 0 } else { self.side.len() };
        self.lines.len().max(side)
    }
}

/// From this width on something stands beside a page.
const WIDE: u16 = 104;
const POLL: Duration = Duration::from_secs(120);

/// The icon of a page's tab, by its name.
fn tab_icon(name: &str) -> Option<char> {
    Some(match name {
        "Code" => icon::CODE,
        "Issues" => icon::ISSUE,
        "Pull requests" => icon::PULL,
        "Discussions" => icon::TALK,
        "Actions" => icon::PLAY,
        "Projects" => icon::TABLE,
        "Releases" => icon::TAG,
        "Wiki" | "Overview" => icon::BOOK,
        "Security" => icon::SHIELD,
        "Insights" => icon::GRAPH,
        "Settings" => icon::GEAR,
        "Repositories" => icon::REPO,
        "Stars" => icon::STAR,
        "Packages" => icon::PACKAGE,
        "People" | "Teams" | "Followers" | "Following" => icon::PEOPLE,
        "Gists" => icon::GIST,
        _ => return None,
    })
}

fn repo_of(route: &str) -> String {
    let (p, _) = pages::parts(route);
    let not = ["orgs", "users", "search", "settings", "gist", "gists", "trending", "topics", "issues", "pulls", "notifications"];
    if p.len() >= 2 && !not.contains(&p[0].as_str()) { format!("{}/{}", p[0], p[1]) } else { String::new() }
}

impl App {
    pub fn new(client: Client, g: crate::probe::Graphics) -> App {
        let app = App::with(client, g, Config::load());
        app.background();
        app
    }

    fn with(client: Client, g: crate::probe::Graphics, config: Config) -> App {
        let (tx, rx) = channel();
        App {
            pics: Pics::new(&client),
            client,
            tx,
            rx,
            pages: vec![],
            here: 0,
            tabs: vec![Tab::default()],
            tab: 0,
            ahead: vec![],
            aim: None,
            next_id: 0,
            over: Over::None,
            over_id: 0,
            note: None,
            find: String::new(),
            unread: 0,
            known: config.seen.clone(),
            config,
            tiles: g.transfer.map(Tiles::new),
            cell: g.cell.unwrap_or((10, 20)),
            ground: g.ground.unwrap_or([24, 24, 24]),
            seen: 0,
            trim: None,
            size: (0, 0),
            drawn: vec![],
            movers: vec![],
            spots: vec![],
            dirty: true,
            quit: false,
            asked_inbox: Instant::now(),
            focus: true,
        }
    }

    /// What is asked for once, apart from pages.
    fn background(&self) {
        self.ask_inbox();
        let (c, tx) = (self.client.clone(), self.tx.clone());
        std::thread::spawn(move || {
            if let Ok(v) = c.kept_only().get("emojis").or_else(|_| c.get("emojis")) {
                crate::md::learn_emoji(&v);
                let _ = tx.send(Msg::Emoji);
                crate::wake::wake();
            }
            let mut all = Vec::new();
            for p in ["user/repos?per_page=100&sort=pushed", "user/starred?per_page=100"] {
                if let Ok(v) = c.get(p) {
                    all.extend(v.as_array().into_iter().flatten().map(|r| r.s("full_name").to_string()));
                }
            }
            let _ = tx.send(Msg::Known(all));
            crate::wake::wake();
            c.tidy();
        });
    }

    fn ask_inbox(&self) {
        let (c, tx) = (self.client.clone(), self.tx.clone());
        std::thread::spawn(move || {
            if let Ok(v) = c.get("notifications?per_page=50") {
                let _ = tx.send(Msg::Inbox(v.as_array().map_or(0, Vec::len) as i64));
                crate::wake::wake();
            }
        });
    }

    fn page(&self) -> Option<&Page> {
        self.pages.get(self.here)
    }

    fn page_mut(&mut self) -> Option<&mut Page> {
        self.pages.get_mut(self.here)
    }

    fn say(&mut self, s: impl Into<String>, bad: bool) {
        self.note = Some((s.into(), bad, Instant::now()));
        self.dirty = true;
    }

    // ------------------------------------------------------------ going

    /// Open an address: here when it is GitHub's, else in the browser.
    pub fn open(&mut self, to: &str) {
        self.over = Over::None;
        self.dirty = true;
        let to = split_face(to).1;
        if let Some(to) = to.strip_prefix("tab:") {
            return self.open_tab(to, false);
        }
        if let Some(k) = to.strip_prefix("act:") {
            // a button: the page's action of that key
            let hit = self.page().and_then(|p| p.doc.as_ref()).and_then(|d| d.acts.iter().find(|a| k.starts_with(a.key))).cloned();
            return hit.map_or((), |a| self.do_act(a));
        }
        if let Some((what, v)) = to.split_once(':').filter(|x| matches!(x.0, "bar" | "style" | "look" | "icons")) {
            match (what, v) {
                ("bar", "menu") => self.pages_menu(),
                ("bar", "new") => self.new_menu(),
                ("bar", "tab") => self.new_tab(),
                ("bar", _) => self.go_line(),
                ("look", v) => self.config.github = v == "github",
                ("icons", v) => self.config.icons = Some(v == "github"),
                _ => self.config.style = Style::from_name(v).unwrap_or(self.config.style),
            }
            self.config.save();
            self.drawn.clear();
            return;
        }
        if let Some(anchor) = to.strip_prefix('#') {
            let anchor = anchor.to_string();
            if let Some(p) = self.page_mut() {
                p.anchor = anchor;
            }
            return self.go_to_anchor();
        }
        let Some(route) = route_of(to) else { return self.browser(to) };
        // the same page at another place: no new page
        let (path, anchor) = route.split_once('#').map_or((route.as_str(), ""), |(a, b)| (a, b));
        if self.page().is_some_and(|p| p.route == path) {
            if anchor.is_empty() {
                return self.load(self.here);
            }
            let anchor = anchor.to_string();
            if let Some(p) = self.page_mut() {
                p.anchor = anchor;
            }
            return self.go_to_anchor();
        }
        let seen = match pages::parts(path).0.as_slice() {
            [o, r, ..] if !repo_of(path).is_empty() => format!("{o}/{r}"),
            _ => String::new(),
        };
        if !seen.is_empty() {
            self.config.saw(&seen);
        }
        self.pages.truncate(self.here + 1);
        self.pages.push(Page {
            id: 0,
            route: path.to_string(),
            doc: None,
            wrong: String::new(),
            loading: false,
            more: false,
            long: false,
            lines: vec![],
            side: vec![],
            order: vec![],
            laid: None,
            sel: None,
            top: 0,
            shift: 0,
            fold: false,
            at: Instant::now(),
            anchor: anchor.to_string(),
        });
        // a long way back is kept as addresses only
        if self.pages.len() > 40 {
            self.pages.remove(0);
        }
        self.here = self.pages.len() - 1;
        if let Some(i) = self.here.checked_sub(12) {
            let p = &mut self.pages[i];
            (p.doc, p.lines, p.side, p.laid) = (None, vec![], vec![], None);
        }
        self.find.clear();
        let Some(i) = self.ahead.iter().position(|a| a.route == path) else { return self.load(self.here) };
        let a = self.ahead.remove(i);
        let p = &mut self.pages[self.here];
        (p.id, p.doc, p.loading, p.at) = (a.id, a.doc, !a.fresh, a.at);
        if a.fresh && a.at.elapsed() > GOOD {
            self.load(self.here);
        }
        if !anchor.is_empty() && self.page().is_some_and(|p| p.doc.is_some()) {
            self.go_to_anchor();
        }
    }

    fn back(&mut self, by: isize) {
        let to = self.here as isize + by;
        if to < 0 || to as usize >= self.pages.len() {
            return;
        }
        self.here = to as usize;
        self.find.clear();
        self.seen_again();
    }

    /// What was changed meanwhile is asked for again.
    fn seen_again(&mut self) {
        self.dirty = true;
        if self.page().is_some_and(|p| !p.loading && (p.doc.is_none() || p.at.elapsed() > Duration::from_secs(60) && !p.long)) {
            self.load(self.here);
        }
    }

    // ------------------------------------------------------------ tabs

    /// Tab `i` takes the place of the one shown.
    fn swap(&mut self, i: usize) {
        let old = &mut self.tabs[self.tab];
        (old.pages, old.here, old.find) = (std::mem::take(&mut self.pages), self.here, std::mem::take(&mut self.find));
        let new = &mut self.tabs[i];
        (self.pages, self.here, self.find) = (std::mem::take(&mut new.pages), new.here, std::mem::take(&mut new.find));
        self.tab = i;
    }

    fn show_tab(&mut self, i: usize) {
        if i == self.tab || i >= self.tabs.len() {
            return;
        }
        self.swap(i);
        self.aim = None;
        self.seen_again();
        self.go_to_anchor();
    }

    fn next_tab(&mut self, on: bool) {
        let n = self.tabs.len();
        self.show_tab((self.tab + if on { 1 } else { n - 1 }) % n);
    }

    /// An address in a tab of its own, shown at once or left in the background.
    fn open_tab(&mut self, to: &str, show: bool) {
        let mut to = split_face(to).1.to_string();
        if to.starts_with('#') {
            to = self.page().map(|p| p.route.clone()).unwrap_or_default() + &to;
        }
        // (a button, or a page elsewhere: no tab for it)
        if !to.starts_with(['/', 'h']) || route_of(&to).is_none() {
            return self.open(&to);
        }
        let was = self.tab;
        self.next_id += 1;
        self.tabs.push(Tab { id: self.next_id, ..Tab::default() });
        self.swap(self.tabs.len() - 1);
        self.open(&to);
        if !show {
            self.swap(was);
            self.say(format!("opened in tab {}", self.tabs.len()), false);
        }
        self.aim = None;
    }

    fn new_tab(&mut self) {
        self.open_tab("/", true);
        self.go_line();
    }

    fn close_tab(&mut self, i: usize) {
        if self.tabs.len() < 2 {
            return self.say("this is the only tab; q leaves", true);
        }
        if i == self.tab {
            self.show_tab(if i + 1 < self.tabs.len() { i + 1 } else { i - 1 });
        }
        self.tabs.remove(i);
        self.tab -= usize::from(self.tab > i);
        self.dirty = true;
    }

    /// The line with the tabs, once there are more than one, and what of it
    /// can be pressed.
    fn tab_line(&self, w: usize) -> (Vec<Span>, Vec<Spot>) {
        let n = self.tabs.len();
        let most = (w.saturating_sub(5) / n).clamp(14, 34);
        let all: Vec<Vec<Span>> = (0..n)
            .map(|i| {
                let page = if i == self.tab { self.page() } else { self.tabs[i].pages.get(self.tabs[i].here) };
                let (sign, name) = page.map_or((icon::HOME, String::new()), tab_name);
                let number = if i < 9 { format!(" {} ", i + 1) } else { " ".into() };
                let mut s = vec![grey(number), grey(format!("{sign} ")), if i == self.tab { b(name) } else { grey(name) }];
                s = cut(&s, most - 3);
                s.push(grey(" × "));
                if i == self.tab {
                    s = s.into_iter().map(|s| s.on(BUTTON)).collect();
                }
                s
            })
            .collect();
        // the one shown is always on the screen
        let wide: Vec<usize> = all.iter().map(|s| width(s)).collect();
        let mut from = 0;
        while from < self.tab && wide[from..=self.tab].iter().sum::<usize>() + 5 > w {
            from += 1;
        }
        let mut line = vec![if from > 0 { grey("‹ ") } else { t("  ") }];
        let (mut x, mut spots) = (2, Vec::new());
        for (i, s) in all.into_iter().enumerate().skip(from) {
            if x + wide[i] + 3 > w {
                line.push(grey("›"));
                return (line, spots);
            }
            let to = x + wide[i];
            spots.push(Spot { row: 0, from: x as u16, to: to as u16, what: Hit::Tab(i) });
            spots.push(Spot { row: 0, from: to as u16 - 3, to: to as u16, what: Hit::CloseTab(i) });
            x = to;
            line.extend(s);
        }
        line.push(grey(" + ").to("bar:tab"));
        (line, spots)
    }

    fn load(&mut self, i: usize) {
        let Some(p) = self.pages.get(i) else { return };
        let (route, first) = (p.route.clone(), p.doc.is_none());
        let id = self.ask_page(route, first);
        let p = &mut self.pages[i];
        (p.id, p.loading, p.more, p.at) = (id, true, false, Instant::now());
        p.wrong.clear();
        self.dirty = true;
    }

    /// Ask for a page: it comes as `Msg::Page` with the number returned. The
    /// `first` time what the disk has of it comes before, or else its main part
    /// as soon as that is here.
    fn ask_page(&mut self, route: String, first: bool) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        let (c, tx) = (self.client.clone(), self.tx.clone());
        let send = move |fresh, doc| {
            let _ = tx.send(Msg::Page { id, fresh, doc });
            crate::wake::wake();
        };
        std::thread::spawn(move || {
            let kept = if first { pages::load(&c.kept_only(), &route, None).ok() } else { None };
            let half = first && kept.is_none();
            if let Some(d) = kept {
                send(false, Ok(d));
            }
            let done = std::sync::atomic::AtomicBool::new(false);
            let doc = std::thread::scope(|s| {
                if half {
                    s.spawn(|| {
                        let mut seen = None;
                        while !done.load(Relaxed) {
                            let now = Some(crate::gh::ARRIVED.load(Relaxed));
                            if now != seen {
                                seen = now;
                                if let Ok(d) = pages::load(&c.half(), &route, None) {
                                    return send(false, Ok(d));
                                }
                            }
                            std::thread::sleep(Duration::from_millis(15));
                        }
                    });
                }
                // (a fault in a page is told, not lost)
                let doc = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pages::load(&c, &route, None)))
                    .unwrap_or_else(|_| Err(Fail::Net("this page could not be shown (a fault in underhub)".into())));
                done.store(true, Relaxed);
                doc
            });
            send(true, doc);
        });
        id
    }

    /// Where a link goes, if that is a page worth loading ahead.
    fn aim_at(&mut self, to: Option<String>) {
        let route = to.and_then(|to| {
            let to = split_face(&to).1;
            let route = if to.starts_with(['/', 'h']) { route_of(to)? } else { return None };
            let path = route.split('#').next().unwrap_or("").to_string();
            // (searches are few in a minute)
            (!path.is_empty() && !path.starts_with("/search") && self.page().is_none_or(|p| p.route != path)).then_some(path)
        });
        match route {
            Some(r) if self.aim.as_ref().is_some_and(|a| a.0 == r) => {}
            r => self.aim = r.map(|r| (r, Instant::now(), false)),
        }
    }

    /// The link of the thing number `i` of the page.
    fn link_of(&self, i: usize) -> Option<String> {
        let item = self.page()?.doc.as_ref()?.items.get(i)?;
        if item.acts.iter().any(|a| a.key == '\n') { None } else { item.go.clone() }
    }

    fn hover(&mut self, x: u16, y: u16) {
        let (x, y) = (x.saturating_sub(1), y.saturating_sub(1));
        let hit = self.spots.iter().rev().find(|s| s.row == y && (s.from..s.to).contains(&x)).map(|s| s.what.clone());
        let to = match hit {
            Some(Hit::Go(to)) => Some(to),
            Some(Hit::Line(i)) => self.link_of(i),
            _ => None,
        };
        self.aim_at(to);
    }

    /// Load the page aimed at, once one has rested on it; else how long until then.
    fn go_ahead(&mut self) -> Option<Duration> {
        let (route, since, false) = self.aim.as_ref()? else { return None };
        if !self.focus || !matches!(self.over, Over::None) || !crate::gh::plenty() {
            return None;
        }
        let left = REST.saturating_sub(since.elapsed());
        if !left.is_zero() {
            return Some(left);
        }
        // (two at a time; the news of one wakes the window)
        if self.ahead.iter().filter(|a| !a.fresh).count() > 1 {
            return None;
        }
        let route = route.clone();
        if let Some(a) = &mut self.aim {
            a.2 = true;
        }
        self.ahead.retain(|a| !a.fresh || a.at.elapsed() < GOOD);
        if !self.ahead.iter().any(|a| a.route == route) {
            let id = self.ask_page(route.clone(), true);
            self.ahead.push(Ahead { id, route, doc: None, fresh: false, at: Instant::now() });
            if self.ahead.len() > 8 {
                self.ahead.remove(0);
            }
        }
        None
    }

    fn load_more(&mut self) {
        let (c, tx) = (self.client.clone(), self.tx.clone());
        let Some(p) = self.page_mut() else { return };
        let Some(next) = p.doc.as_ref().and_then(|d| d.next.clone()).filter(|_| !p.more && !p.loading) else { return };
        p.more = true;
        let (id, route) = (p.id, p.route.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::More { id, doc: pages::load(&c, &route, Some(&next)) });
            crate::wake::wake();
        });
        self.dirty = true;
    }

    fn go_to_anchor(&mut self) {
        self.lay();
        let h = self.body();
        let Some(p) = self.page_mut() else { return };
        if p.anchor.is_empty() {
            return;
        }
        let Some(d) = &p.doc else { return };
        // (`L10-L20` goes to its first line; headings are matched by their words)
        let a = p.anchor.split('-').next().filter(|a| a.starts_with('L') && a.len() > 1).unwrap_or(&p.anchor).to_string();
        let plain = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
        let line = match d.items.iter().position(|i| i.anchor == a) {
            Some(i) => {
                p.sel = Some(i);
                p.lines.iter().position(|l| l.item == Some(i))
            }
            None => p
                .lines
                .iter()
                .position(|l| l.spans.iter().any(|s| s.look.bold) && plain(&a) == plain(&l.spans.iter().map(|s| s.text.as_str()).collect::<String>())),
        };
        if let Some(l) = line {
            p.top = l.saturating_sub(h / 4);
            p.anchor.clear();
        }
        self.dirty = true;
    }

    fn browser(&mut self, url: &str) {
        let url = web(url);
        if !(url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:")) {
            return self.say("not an address the browser opens", true);
        }
        let null = std::process::Stdio::null;
        let r = std::process::Command::new("xdg-open").arg(&url).stdin(null()).stdout(null()).stderr(null()).spawn();
        match r {
            Ok(mut p) => {
                std::thread::spawn(move || p.wait());
                self.say(format!("opened in the browser: {url}"), false);
            }
            Err(e) => self.say(format!("xdg-open: {e}"), true),
        }
    }

    fn copy(&mut self, s: &str) {
        use base64::Engine as _;
        // OSC 52: the terminal puts it on the clipboard, over ssh too
        let mut out = std::io::stdout().lock();
        let _ = write!(out, "\x1b]52;c;{}\x07", base64::engine::general_purpose::STANDARD.encode(s));
        let _ = out.flush();
        drop(out);
        let first = pages::first_line(s).chars().take(60).collect::<String>();
        self.say(format!("copied: {first}"), false);
    }

    // ------------------------------------------------------------ messages

    fn take(&mut self, m: Msg) {
        let was = self.dirty;
        self.dirty = true;
        self.trim = Some(Instant::now());
        match m {
            Msg::Page { id, fresh, doc } if self.ahead.iter().any(|a| a.id == id) => {
                self.dirty = was;
                match doc {
                    Ok(d) => {
                        if let Some(a) = self.ahead.iter_mut().find(|a| a.id == id) {
                            (a.doc, a.fresh, a.at) = (Some(d), fresh, Instant::now());
                        }
                    }
                    Err(_) => self.ahead.retain(|a| a.id != id),
                }
            }
            Msg::Page { id, fresh, doc } => {
                let shown = self.pages.iter().any(|p| p.id == id);
                let Some(p) = page_of(&mut self.pages, &mut self.tabs, id) else { return };
                if fresh {
                    p.loading = false;
                }
                match doc {
                    Ok(d) => {
                        // what was chosen stays chosen, by where it goes
                        let old = p.sel.and_then(|i| p.doc.as_ref()?.items.get(i).cloned());
                        let same = |a: &Item, b: &Item| a.go == b.go && a.anchor == b.anchor && a.words == b.words;
                        p.sel = match (&old, p.sel) {
                            (Some(o), Some(i)) if d.items.get(i).is_some_and(|n| same(o, n)) => Some(i),
                            (Some(o), i) => {
                                d.items.iter().position(|n| same(o, n)).or(i.map(|i| i.min(d.items.len().saturating_sub(1)))).filter(|_| !d.items.is_empty())
                            }
                            _ => None,
                        };
                        (p.doc, p.laid, p.wrong, p.long) = (Some(d), None, String::new(), false);
                        if shown && !p.anchor.is_empty() {
                            self.go_to_anchor();
                        }
                    }
                    Err(e) => {
                        p.wrong = e.to_string();
                        // (what is shown of the disk stays, with the reason)
                        if p.doc.is_some() {
                            self.say(e.to_string(), true);
                        }
                    }
                }
            }
            Msg::More { id, doc } => {
                let Some(p) = page_of(&mut self.pages, &mut self.tabs, id) else { return };
                p.more = false;
                match doc {
                    Ok(d) => {
                        if let Some(all) = &mut p.doc {
                            all.append(d);
                        }
                        (p.laid, p.long) = (None, true);
                    }
                    Err(e) => {
                        if let Some(d) = &mut p.doc {
                            d.next = None;
                        }
                        self.say(format!("the rest did not come: {e}"), true);
                    }
                }
            }
            Msg::Sent { id, tab, call, form, answer } => {
                let open = form && id == self.over_id;
                match answer {
                    Ok(v) => {
                        self.ahead.clear();
                        if open {
                            self.over = Over::None;
                        }
                        self.say(if call.done.is_empty() { "done".into() } else { call.done.clone() }, false);
                        let now = self.tabs[self.tab].id;
                        if now == tab {
                            self.after(&call.then, &v);
                        } else if let Some(i) = self.tabs.iter().position(|t| t.id == tab) {
                            let (was, over) = (self.tab, std::mem::replace(&mut self.over, Over::None));
                            self.swap(i);
                            self.after(&call.then, &v);
                            self.swap(was);
                            self.over = over;
                        }
                    }
                    Err(e) => {
                        if let (true, Over::Form(f)) = (open, &mut self.over) {
                            f.sending = false;
                            f.wrong = e.to_string();
                        } else {
                            self.say(e.to_string(), true);
                        }
                    }
                }
            }
            Msg::List { field, form, list } => {
                if form == self.over_id
                    && let Over::Form(e) = &mut self.over
                {
                    match list {
                        Ok(l) => e.got(field, l),
                        Err(x) => {
                            e.wrong = x.to_string();
                            e.got(field, vec![]);
                        }
                    }
                }
            }
            Msg::Choices(id, list) => {
                if let Over::Choose { all, wrong, .. } = &mut self.over
                    && id == self.over_id
                {
                    match list {
                        Ok(l) => *all = Some(l),
                        Err(e) => *wrong = e.to_string(),
                    }
                }
            }
            Msg::Inbox(n) => self.unread = n,
            Msg::Known(all) => {
                for x in all {
                    if !self.known.contains(&x) {
                        self.known.push(x);
                    }
                }
            }
            Msg::Say(s, bad) => self.say(s, bad),
            // pages laid out before the list was here get theirs
            Msg::Emoji => {}
        }
    }

    fn after(&mut self, t: &Then, v: &Value) {
        match t {
            Then::Refresh => {
                // (GitHub needs a moment before its lists show a change)
                std::thread::sleep(Duration::from_millis(150));
                self.load(self.here);
                self.ask_inbox();
            }
            Then::Back => {
                self.back(-1);
                self.load(self.here);
            }
            Then::Go(to) => self.open(to),
            Then::GoTo(field) => {
                let to = v.s(field).to_string();
                match route_of(&to) {
                    Some(r) => self.open(&r),
                    None if !to.is_empty() => self.open(&format!("/{to}")),
                    None => self.load(self.here),
                }
            }
        }
    }

    // ------------------------------------------------------------ doing

    fn act(&mut self, what: Do) {
        self.dirty = true;
        match what {
            Do::Go(to) => self.open(&to),
            Do::Browser(u) => {
                self.over = Over::None;
                self.browser(&u);
            }
            Do::Copy(s) => {
                self.over = Over::None;
                self.copy(&s);
            }
            Do::Menu(m) => self.over = Over::menu("", m),
            Do::Choose { title, path, value, words, to } => self.choose(title, path, value, words, to),
            Do::Call(c) => self.ask(Box::new(c)),
            Do::Form(f) => self.form(f),
            Do::Download { path, name } => {
                self.over = Over::None;
                self.download(path, &name);
            }
            Do::Clone { url, name } => {
                let folder = format!("{}/{name}", self.config.folder.trim_end_matches('/'));
                self.form(Form {
                    title: format!("Clone {url}"),
                    fields: vec![field("folder", "Into the folder", Kind::Line).is(folder).must()],
                    call: call("CLONE", url, Value::Null, ""),
                    edit: None,
                    goes: false,
                });
            }
            Do::Checkout { repo, number } => {
                let name = repo.split('/').next_back().unwrap_or("");
                let folder = format!("{}/{name}", self.config.folder.trim_end_matches('/'));
                self.form(Form {
                    title: format!("Check out #{number}"),
                    fields: vec![field("folder", format!("The clone of {repo}"), Kind::Line).is(folder).must()],
                    call: call("CHECKOUT", number.to_string(), Value::Null, ""),
                    edit: None,
                    goes: false,
                });
            }
            Do::Upload { path, repo_file, branch } => {
                let mut f =
                    vec![field("file", "The file on this computer", Kind::Line).is("~/").must(), field("name", "Its name there (empty: the same)", Kind::Line)];
                if repo_file {
                    f.push(field("message", "Commit message", Kind::Line).is("Add a file").must());
                }
                self.form(Form {
                    title: "Upload".into(),
                    fields: f,
                    call: call(if repo_file { "UPFILE" } else { "UPASSET" }, path, Value::String(branch), ""),
                    edit: None,
                    goes: false,
                });
            }
        }
    }

    fn form(&mut self, f: Form) {
        self.over_id += 1;
        for (i, x) in f.fields.iter().enumerate() {
            let Kind::From { path, value, words, .. } = x.kind.clone() else { continue };
            let (c, tx, id) = (self.client.clone(), self.tx.clone(), self.over_id);
            std::thread::spawn(move || {
                let list = c.get(&path).map(|v| {
                    let one = |x: &Value, k: &str| x.at(k).as_i64().map_or_else(|| x.s(k).to_string(), |n| n.to_string());
                    v.as_array().into_iter().flatten().map(|x| (one(x, value), one(x, words))).collect()
                });
                let _ = tx.send(Msg::List { field: i, form: id, list });
                crate::wake::wake();
            });
        }
        let edit = f.edit;
        let mut e = Editing::new(f);
        if let Some(i) = edit {
            e.at = i;
            e.text.set(e.form.fields[i].value.clone());
        }
        self.over = Over::Form(e);
        if edit.is_some() {
            self.editor();
        }
    }

    /// Ask first when it must be asked, else send.
    fn ask(&mut self, c: Box<Call>) {
        if c.ask.is_some() {
            self.over = Over::Ask { call: c, typed: Draft::default() };
        } else {
            self.send(c);
        }
    }

    fn send(&mut self, c: Box<Call>) {
        let form = matches!(self.over, Over::Form(_));
        if form && self.local(&c) {
            self.over = Over::None;
            return;
        }
        match &mut self.over {
            // a form that is also asked about: the question comes after it
            Over::Form(_) if c.ask.is_some() => {
                self.over = Over::Ask { call: c, typed: Draft::default() };
                return;
            }
            Over::Form(e) => e.sending = true,
            _ => {
                self.over = Over::None;
                self.say("sending…", false);
            }
        }
        let (cl, tx, id, tab) = (self.client.clone(), self.tx.clone(), self.over_id, self.tabs[self.tab].id);
        std::thread::spawn(move || {
            let answer = crate::send::send(&cl, &c);
            let _ = tx.send(Msg::Sent { id, tab, call: c, form, answer });
            crate::wake::wake();
        });
    }

    /// What is done on this computer: true when it was that.
    fn local(&mut self, c: &Call) -> bool {
        let Over::Form(e) = &self.over else { return false };
        let get = |k: &str| e.form.fields.iter().find(|f| f.at == k).map_or(String::new(), |f| f.value.trim().to_string());
        let (tx, cl) = (self.tx.clone(), self.client.clone());
        let tell = move |r: Result<String, String>| {
            let (s, bad) = r.map_or_else(|e| (e, true), |s| (s, false));
            let _ = tx.send(Msg::Say(s, bad));
            crate::wake::wake();
        };
        let path = c.path.clone();
        match c.method {
            "CLONE" => {
                let typed = get("folder");
                if let Some((up, _)) = typed.rsplit_once('/') {
                    self.config.folder = up.to_string();
                    self.config.save();
                }
                self.say(format!("cloning into {typed}…"), false);
                std::thread::spawn(move || {
                    let to = expand(&typed);
                    tell(git(None, &["clone", "--", &path, &to.to_string_lossy()]).map(|()| format!("cloned into {typed}")));
                });
            }
            "CHECKOUT" => {
                let typed = get("folder");
                self.say(format!("fetching #{path}…"), false);
                std::thread::spawn(move || {
                    let dir = expand(&typed);
                    let branch = format!("pr-{path}");
                    let r = git(Some(&dir), &["fetch", "origin", &format!("pull/{path}/head")])
                        .and_then(|()| git(Some(&dir), &["switch", "-C", &branch, "FETCH_HEAD"]));
                    tell(r.map(|()| format!("{typed} is on {branch}")));
                });
            }
            "UPFILE" | "UPASSET" => {
                let (file, name, message) = (expand(&get("file")), get("name"), get("message"));
                let name = if name.is_empty() { file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() } else { name };
                let (repo_file, branch) = (c.method == "UPFILE", c.body.as_str().unwrap_or("").to_string());
                self.say(format!("uploading {name}…"), false);
                std::thread::spawn(move || {
                    let r = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()));
                    tell(r.and_then(|b| {
                        crate::send::upload(&cl, &path, repo_file, &branch, &name, &message, &b).map(|_| format!("{name} is up")).map_err(|e| e.to_string())
                    }));
                });
            }
            _ => return false,
        }
        true
    }

    fn download(&mut self, path: String, name: &str) {
        // (a name from the net is a name only, never a way to another folder)
        let name: String = name.chars().map(|c| if c == '/' || c == '\0' || c.is_control() { '-' } else { c }).collect();
        let name = name.trim_start_matches('.').to_string();
        let dir = std::env::var_os("XDG_DOWNLOAD_DIR").map_or_else(|| expand("~/Downloads"), PathBuf::from);
        let _ = std::fs::create_dir_all(&dir);
        let to = free_name(&dir, if name.is_empty() { "download" } else { &name });
        self.say(format!("downloading {}…", to.display()), false);
        let (c, tx) = (self.client.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let accept = if path.contains("/releases/assets/") {
                "application/octet-stream"
            } else if path.contains("/contents/") {
                "application/vnd.github.raw+json"
            } else {
                "application/vnd.github+json"
            };
            let m = match c.download(&path, accept, &to) {
                Ok(n) => Msg::Say(format!("{} ({})", to.display(), pages::bytes(n as i64)), false),
                Err(e) => Msg::Say(e.to_string(), true),
            };
            let _ = tx.send(m);
            crate::wake::wake();
        });
    }

    /// The field being filled in, in the user's editor.
    fn editor(&mut self) {
        let Over::Form(e) = &mut self.over else { return };
        let f = &e.form.fields[e.at];
        // the name tells the editor how to colour it
        let ending = f.b64.then(|| e.form.title.rsplit('/').next()?.rsplit_once('.').map(|x| x.1.to_string())).flatten().unwrap_or_else(|| "md".into());
        let ending: String = ending.chars().filter(char::is_ascii_alphanumeric).collect();
        let dir = crate::gh::cache_dir().join("edit");
        let _ = crate::gh::private_dir(&dir);
        let file = dir.join(format!("{}.{ending}", std::process::id()));
        if let Err(x) = std::fs::write(&file, e.text.as_bytes()) {
            e.wrong = x.to_string();
            return;
        }
        let editor = ["VISUAL", "EDITOR"]
            .iter()
            .find_map(|v| std::env::var(v).ok().filter(|e| !e.trim().is_empty()))
            .or_else(|| ["micro", "nvim", "nano", "vi"].iter().find(|p| found(p)).map(|p| (*p).to_string()));
        let Some(editor) = editor else {
            e.wrong = "no editor: set EDITOR".into();
            return;
        };
        let raw = underlay::term::saved_mode();
        let mut out = Vec::new();
        if let Some(t) = &mut self.tiles {
            t.forget(&mut out);
        }
        out.extend_from_slice(crate::input::PASTE_OFF);
        out.extend_from_slice(underlay::term::LEAVE);
        let mut so = std::io::stdout();
        let _ = so.write_all(&out).and_then(|()| so.flush());
        // EDITOR may hold arguments ("code --wait"): a shell takes it apart
        let r = std::process::Command::new("sh").args(["-c", "stty sane; exec $0 \"$1\"", &editor]).arg(&file).status();
        if let Ok(m) = raw {
            let _ = rustix::termios::tcsetattr(std::io::stdin(), rustix::termios::OptionalActions::Flush, &m);
        }
        let _ = so.write_all(underlay::term::ENTER).and_then(|()| so.write_all(crate::input::PASTE_ON)).and_then(|()| so.flush());
        self.drawn.clear();
        self.dirty = true;
        match (r, std::fs::read_to_string(&file)) {
            (Ok(s), Ok(text)) if s.success() => {
                // (an editor ends the last line; a title has none)
                let text = if matches!(e.form.fields[e.at].kind, Kind::Line) { text.trim().replace('\n', " ") } else { text };
                e.text.set(text);
                e.keep();
            }
            (Err(x), _) => e.wrong = format!("{editor}: {x}"),
            (_, Err(x)) => e.wrong = x.to_string(),
            _ => e.wrong = format!("{editor} ended with a failure: nothing was taken over"),
        }
        let _ = std::fs::remove_file(&file);
    }

    // ------------------------------------------------------------ keys

    /// Actions here: of what is chosen, then of the page.
    fn do_act(&mut self, a: Act) {
        match a.what {
            Do::Menu(m) => self.over = Over::menu(a.label, m),
            w => self.act(w),
        }
        self.dirty = true;
    }

    /// The menu behind the three bars.
    fn pages_menu(&mut self) {
        let mut m: Vec<Act> =
            TOP.iter().enumerate().map(|(i, (name, to, i_))| act((b'1' + i as u8) as char, format!("{i_} {name}"), Do::Go((*to).into()))).collect();
        for (k, i, name, to) in [
            ('d', icon::TALK, "Discussions", "/discussions"),
            ('p', icon::TABLE, "Projects", "/projects"),
            ('t', icon::FLAME, "Trending", "/trending"),
            ('o', icon::ORG, "Your organizations", "/organizations"),
            ('u', icon::PERSON, "Your profile", ""),
            ('s', icon::GEAR, "Settings", "/settings"),
        ] {
            let to = if to.is_empty() { format!("/{}", self.client.me) } else { to.into() };
            m.push(act(k, format!("{i} {name}"), Do::Go(to)));
        }
        m.extend(self.config.seen.iter().filter(|s| s.contains('/')).take(8).map(|s| act(' ', format!("{} {s}", icon::REPO), Do::Go(format!("/{s}")))));
        self.over = Over::menu("GitHub", m);
        self.dirty = true;
    }

    /// The menu behind the plus.
    fn new_menu(&mut self) {
        let repo = self.page().map(|p| repo_of(&p.route)).unwrap_or_default();
        let mut m = vec![act('t', format!("{} New tab  ctrl-t", icon::PLUS), Do::Go("bar:tab".into()))];
        if !repo.is_empty() {
            m.push(act('i', format!("{} New issue in {repo}", icon::ISSUE), Do::Go(format!("/{repo}/issues/new"))));
            m.push(act('p', format!("{} New pull request in {repo}", icon::PULL), Do::Go(format!("/{repo}/compare"))));
        }
        m.push(act('r', format!("{} New repository", icon::REPO), pages::new_repo()));
        m.push(act('g', format!("{} New gist", icon::GIST), pages::new_gist()));
        m.push(act('o', format!("{} New organization", icon::ORG), Do::Browser("/organizations/plan".into())));
        m.push(act('m', format!("{} Import a repository", icon::DOWNLOAD), Do::Browser("/new/import".into())));
        self.over = Over::menu("Create new", m);
        self.dirty = true;
    }

    /// Something of a list, found by typing.
    fn choose(&mut self, title: String, path: String, value: &'static str, words: &'static str, to: String) {
        self.over_id += 1;
        let id = self.over_id;
        self.over = Over::Choose { title, text: Draft::default(), sel: 0, all: None, to, wrong: String::new() };
        let (c, tx) = (self.client.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let list = c.get(&path).map(|v| {
                // (a tree of files is one: folders are left out)
                let l = if v.is_array() { v.clone() } else { v.at("tree").clone() };
                let text = |x: &Value, k: &str| x.at(k).as_str().map_or_else(|| x.at(k).to_string(), str::to_string);
                l.as_array().into_iter().flatten().filter(|x| x.s("type") != "tree").map(|x| (text(x, value), text(x, words))).collect()
            });
            let _ = tx.send(Msg::Choices(id, list));
            crate::wake::wake();
        });
        self.dirty = true;
    }

    fn acts(&self) -> (Vec<Act>, Vec<Act>) {
        let Some(p) = self.page() else { return (vec![], vec![]) };
        let Some(d) = &p.doc else { return (vec![], vec![]) };
        let item = p.sel.filter(|i| self.visible(*i)).and_then(|i| d.items.get(i)).map_or(vec![], |i| i.acts.clone());
        (item, d.acts.clone())
    }

    fn visible(&self, i: usize) -> bool {
        let Some(p) = self.page() else { return false };
        let h = self.body();
        let from = if p.doc.as_ref().is_some_and(|d| d.side_left) { 0 } else { p.top };
        p.lines.iter().skip(p.top).take(h).any(|l| l.has(i)) || p.side.iter().skip(from).take(h).any(|l| l.has(i))
    }

    /// Is what is chosen beside the page?
    fn beside(&self) -> bool {
        self.page().is_some_and(|p| p.sel.is_some_and(|i| p.side.iter().any(|l| l.has(i))))
    }

    fn enter(&mut self) {
        let Some(p) = self.page() else { return };
        let Some(i) = p.sel.filter(|i| self.visible(*i)).and_then(|i| p.doc.as_ref()?.items.get(i).cloned()) else { return };
        if let Some(a) = i.acts.iter().find(|a| a.key == '\n') {
            return match &a.what {
                Do::Menu(m) => {
                    self.over = Over::menu(a.label.clone(), m.clone());
                    self.dirty = true;
                }
                w => self.act(w.clone()),
            };
        }
        match i.go {
            Some(to) => self.open(&to),
            None => self.menu(),
        }
    }

    /// The links in what is chosen: their words and where they go.
    fn links(&self) -> Vec<(String, String)> {
        let Some(p) = self.page() else { return vec![] };
        let Some(sel) = p.sel.filter(|i| self.visible(*i)) else { return vec![] };
        let own = p.doc.as_ref().and_then(|d| d.items.get(sel)?.go.clone());
        let mut out: Vec<(String, String)> = Vec::new();
        for s in p.lines.iter().chain(&p.side).filter(|l| l.has(sel)).flat_map(|l| &l.spans) {
            let Some(to) = s.link.as_deref().filter(|l| own.as_deref() != Some(l) && !["face:", "pic:", "act:", "own:"].iter().any(|x| l.starts_with(x)))
            else {
                continue;
            };
            // (a link over two spans or lines is one)
            match out.iter_mut().find(|o| o.1 == to) {
                Some(o) if o.0.chars().count() < 60 && !o.0.contains(s.text.trim()) => o.0 = format!("{} {}", o.0, s.text.trim()),
                Some(_) => {}
                None => out.push((s.text.trim().to_string(), to.to_string())),
            }
        }
        out
    }

    fn menu(&mut self) {
        let (mut all, page) = self.acts();
        // a key the chosen thing uses is that thing's
        let used: Vec<char> = all.iter().map(|a| a.key).collect();
        all.extend(page.into_iter().map(|a| Act { key: if used.contains(&a.key) { ' ' } else { a.key }, ..a }));
        let links = self.links();
        if !links.is_empty() {
            let m = links.into_iter().map(|(words, to)| act(' ', words, Do::Go(to))).collect();
            all.insert(0, act('i', "links in it…", Do::Menu(m)));
        }
        if let Some(to) = self.page().and_then(|p| p.sel).and_then(|i| self.link_of(i)) {
            all.push(act(' ', "open in a new tab  ctrl-o", Do::Go(format!("tab:{}", split_face(&to).1))));
        }
        let route = self.page().map(|p| p.route.clone()).unwrap_or_default();
        all.push(act('y', "copy the address", Do::Copy(web(&route))));
        all.push(act('o', "open in the browser", Do::Browser(route)));
        self.over = Over::menu("What to do", all);
        self.dirty = true;
    }

    fn go_line(&mut self) {
        self.over = Over::Go { text: Draft::default(), sel: 0, found: vec![] };
        self.suggest();
        self.dirty = true;
    }

    /// What the line that goes anywhere offers for the words typed.
    fn suggest(&mut self) {
        let repo = self.page().map(|p| repo_of(&p.route)).unwrap_or_default();
        let Over::Go { text, found, .. } = &mut self.over else { return };
        let s = text.trim().to_string();
        found.clear();
        let low = s.to_lowercase();
        // names that start so first, then those with it anywhere
        let mut hits: Vec<&String> = self.known.iter().filter(|k| k.to_lowercase().contains(&low)).collect();
        hits.sort_by_key(|k| !(k.to_lowercase().starts_with(&low) || k.split('/').next_back().is_some_and(|n| n.to_lowercase().starts_with(&low))));
        let to = address(&s, &repo);
        if s.is_empty() {
            found.extend(hits.into_iter().take(12).map(|k| (vec![c(k.clone(), BLUE)], format!("/{k}"))));
            return;
        }
        let search = to.starts_with("/search") && crate::pages::route_of(&s).is_none();
        if !search {
            found.push((vec![t("go to "), c(to.clone(), BLUE)], to));
        }
        found.push((vec![t("search GitHub for "), b(s.clone())], format!("/search?q={}", crate::gh::enc(&s))));
        // one repository of yours by its whole name is likelier than a search
        let exact = hits.iter().position(|k| k.split('/').next_back().is_some_and(|n| n.eq_ignore_ascii_case(&s)));
        if !repo.is_empty() {
            let here = |kind: &str| format!("/search?q={}&type={kind}", crate::gh::enc(&format!("repo:{repo} {s}")));
            found.push((vec![t(format!("code of {repo} with ")), b(s.clone())], here("code")));
            found.push((vec![t(format!("issues of {repo} with ")), b(s.clone())], format!("/{repo}/issues?q={}", crate::gh::enc(&format!("is:open {s}")))));
        }
        for (i, k) in hits.into_iter().take(14).enumerate() {
            let line = (vec![c(k.clone(), BLUE)], format!("/{k}"));
            if exact == Some(i) && search { found.insert(0, line) } else { found.push(line) }
        }
    }

    fn key(&mut self, k: Key) {
        self.dirty = true;
        if let Key::Focus(on) = k {
            self.focus = on;
            if on && self.asked_inbox.elapsed() > POLL {
                self.asked_inbox = Instant::now();
                self.ask_inbox();
            }
            return;
        }
        if k == Key::CtrlC {
            self.quit = true;
            return;
        }
        if let Key::Mouse(m, x, y) = k {
            return self.mouse(m, x, y);
        }
        if !matches!(self.over, Over::None) {
            let out = self.over.key(&k);
            match out {
                Out::Stay => self.suggest(),
                Out::Close => self.over = Over::None,
                Out::Do(d) => {
                    self.over = Over::None;
                    self.act(d);
                }
                Out::Send(c) => self.send(c),
                Out::Go(to) => self.open(&to),
                Out::Editor => self.editor(),
                Out::Find(s) => {
                    self.over = Over::None;
                    self.find = s;
                    self.look(true, true);
                }
            }
            return;
        }
        let h = self.body();
        match k {
            Key::Char('n') if !self.find.is_empty() => return self.look(true, false),
            Key::Char('N') if !self.find.is_empty() => return self.look(false, false),
            Key::Esc if !self.find.is_empty() => {
                self.find.clear();
                return;
            }
            _ => {}
        }
        if let Key::Char(ch) = k
            && !matches!(
                ch,
                '/' | '.' | '?' | 'q' | 'j' | 'k' | 'g' | 'G' | 'o' | 'y' | ' ' | '1'..='9' | '[' | ']' | '{' | '}' | ',' | 'S' | '0' | '+' | '<' | '>'
            )
        {
            let (item, page) = self.acts();
            let links = if ch == 'i' { self.links() } else { vec![] };
            if let Some(a) = item.into_iter().chain(page).find(|a| a.key == ch) {
                return self.do_act(a);
            }
            if !links.is_empty() {
                self.over = Over::menu("Links in it", links.into_iter().map(|(words, to)| act(' ', words, Do::Go(to))).collect());
                return;
            }
        }
        match k {
            Key::Char('q') => self.quit = true,
            Key::Char('/') => self.go_line(),
            Key::Char('.') => self.menu(),
            Key::Char('?') => self.over = Over::Help,
            Key::Char('0') => self.pages_menu(),
            Key::Char('+') => self.new_menu(),
            Key::Char('S') => {
                let (to, words) = if self.config.github { ("look:terminal", "the terminal's own colours") } else { ("look:github", "GitHub's colours") };
                self.act(Do::Go(to.into()));
                self.say(words, false);
            }
            Key::Char(',') => {
                let now = |on: bool| if on { "  (now)" } else { "" };
                let styles = Style::ALL
                    .iter()
                    .map(|s| act(' ', format!("{}{}", s.name(), now(*s == self.config.style)), Do::Go(format!("style:{}", s.name()))))
                    .collect();
                let (gh, icons) = (self.config.github, self.config.icons == Some(true));
                self.over = Over::menu(
                    "Appearance",
                    vec![
                        act('g', format!("GitHub's dark colours{}", now(gh)), Do::Go("look:github".into())),
                        act('t', format!("The terminal's own colours{}", now(!gh)), Do::Go("look:terminal".into())),
                        act('i', format!("GitHub's icons (a Nerd Font){}", now(icons)), Do::Go("icons:github".into())),
                        act('p', format!("Plain signs instead of icons{}", now(!icons)), Do::Go("icons:plain".into())),
                        act('d', "How pictures are drawn", Do::Menu(styles)),
                    ],
                );
            }
            Key::Char('j') | Key::Down => self.step(true),
            Key::Char('k') | Key::Up => self.step(false),
            Key::Char(' ') | Key::PageDown | Key::CtrlD => self.scroll(if k == Key::CtrlD { h / 2 } else { h.saturating_sub(2) } as isize),
            Key::PageUp | Key::CtrlU => self.scroll(-(if k == Key::CtrlU { h / 2 } else { h.saturating_sub(2) } as isize)),
            Key::Char('g') | Key::Home => self.end(false),
            Key::Char('G') | Key::End => self.end(true),
            Key::Enter => self.enter(),
            Key::Esc | Key::Backspace | Key::Char('[') => self.back(-1),
            Key::Char(']') => self.back(1),
            Key::Char('}') => self.mark(true),
            Key::Char('{') => self.mark(false),
            Key::Tab | Key::BackTab => self.tab(k == Key::Tab),
            Key::Char(ch @ '1'..='8') => self.open(TOP[ch as usize - '1' as usize].1),
            Key::Left | Key::Right => {
                if self.cross(k == Key::Right) {
                    return;
                }
                if let Some(p) = self.page_mut() {
                    p.shift = if k == Key::Left { p.shift.saturating_sub(16) } else { p.shift + 16 };
                    p.laid = None;
                }
            }
            Key::Char('z') => {
                if let Some(p) = self.page_mut() {
                    (p.fold, p.shift, p.laid) = (!p.fold, 0, None);
                }
            }
            Key::Char('<') | Key::TabBefore => self.next_tab(false),
            Key::Char('>') | Key::TabAfter => self.next_tab(true),
            Key::Alt(n) => self.show_tab(usize::from(n) - 1),
            Key::CtrlT => self.new_tab(),
            Key::CtrlW => self.close_tab(self.tab),
            Key::CtrlO => match self.page().and_then(|p| p.sel).and_then(|i| self.link_of(i)) {
                Some(to) => self.open_tab(&to, false),
                None => self.say("choose a link first: j and k move", true),
            },
            Key::CtrlR => self.load(self.here),
            Key::CtrlF => self.over = Over::Find(Draft::default()),
            Key::Char('y') => {
                let item = self.page().and_then(|p| p.doc.as_ref()?.items.get(p.sel?)).cloned();
                let what = match item {
                    Some(Item { go: Some(g), .. }) => web(&g),
                    Some(i) if !i.words.is_empty() => i.words,
                    _ => self.page().map(|p| web(&p.route)).unwrap_or_default(),
                };
                self.copy(&what);
            }
            Key::Char('o') => {
                let route = self.page().map(|p| p.route.clone()).unwrap_or_default();
                self.browser(&route);
            }
            _ => {}
        }
    }

    /// Between the page and what stands beside it.
    fn cross(&mut self, right: bool) -> bool {
        let (h, beside) = (self.body(), self.beside());
        let Some(p) = self.page_mut() else { return false };
        let Some(d) = &p.doc else { return false };
        if p.side.is_empty() || p.shift > 0 && !beside || beside != (right == d.side_left) {
            return false;
        }
        let to = if beside {
            p.lines.iter().skip(p.top).take(h).find_map(|l| l.item)
        } else {
            let from = if d.side_left { 0 } else { p.top };
            // (where one is in the menu, else its first line)
            let here = d.nav.iter().filter(|n| !n.to.is_empty()).position(|n| n.here).filter(|_| d.side_left);
            here.and_then(|n| p.side.iter().filter_map(|l| l.item).nth(n)).or_else(|| p.side.iter().skip(from).take(h).find_map(|l| l.item))
        };
        if to.is_some() {
            p.sel = to;
        }
        to.is_some()
    }

    fn tab(&mut self, on: bool) {
        let Some(d) = self.page().and_then(|p| p.doc.as_ref()) else { return };
        let n = d.tabs.len();
        if n < 2 {
            return;
        }
        let to = d.tabs[(d.tab + if on { 1 } else { n - 1 }) % n].1.clone();
        self.replace(&to);
    }

    /// A tab takes the place of the page: back leads to where one came from.
    fn replace(&mut self, to: &str) {
        let n = self.here;
        self.open(to);
        if self.here == n + 1 && n > 0 {
            self.pages.remove(n);
            self.here = n;
        }
    }

    fn mouse(&mut self, m: Mouse, x: u16, y: u16) {
        let (x, y) = (x.saturating_sub(1), y.saturating_sub(1));
        let hit = self.spots.iter().rev().find(|s| s.row == y && (s.from..s.to).contains(&x)).map(|s| s.what.clone());
        let over = !matches!(self.over, Over::None);
        match m {
            Mouse::WheelUp | Mouse::WheelDown if over => {
                let k = if m == Mouse::WheelUp { Key::Up } else { Key::Down };
                self.over.key(&k);
            }
            Mouse::Move => {}
            Mouse::Middle | Mouse::CtrlLeft if over => {}
            Mouse::Middle | Mouse::CtrlLeft => match hit {
                Some(Hit::Tab(i) | Hit::CloseTab(i)) if m == Mouse::Middle => self.close_tab(i),
                Some(Hit::Go(to)) if to != "own:" => self.open_tab(&to, false),
                Some(Hit::Go(_)) => {
                    // (a thing's own words: where that thing goes)
                    let line = self.spots.iter().find_map(|s| match s.what {
                        Hit::Line(i) if s.row == y && (s.from..s.to).contains(&x) => Some(i),
                        _ => None,
                    });
                    if let Some(to) = line.and_then(|i| self.link_of(i)) {
                        self.open_tab(&to, false);
                    }
                }
                Some(Hit::Line(i)) => {
                    if let Some(to) = self.link_of(i) {
                        self.open_tab(&to, false);
                    }
                }
                _ => {}
            },
            Mouse::WheelUp => self.scroll(-3),
            Mouse::WheelDown => self.scroll(3),
            Mouse::Right if over => self.over = Over::None,
            Mouse::Left | Mouse::Right => match hit {
                Some(Hit::Over(i)) => {
                    match &mut self.over {
                        Over::Menu { sel, .. } | Over::Go { sel, .. } | Over::Choose { sel, .. } => *sel = i,
                        _ => return,
                    }
                    self.key(Key::Enter);
                }
                _ if over => {}
                Some(Hit::Tab(i)) => self.show_tab(i),
                Some(Hit::CloseTab(i)) if m == Mouse::Left => self.close_tab(i),
                Some(Hit::Go(to)) if to == "own:" && m == Mouse::Left => {
                    let line = self.spots.iter().find_map(|s| match s.what {
                        Hit::Line(i) if s.row == y && (s.from..s.to).contains(&x) => Some(i),
                        _ => None,
                    });
                    if let (Some(i), Some(p)) = (line, self.page_mut()) {
                        p.sel = Some(i);
                        self.enter();
                    }
                }
                Some(Hit::Go(to)) if m == Mouse::Left => {
                    if self.page().and_then(|p| p.doc.as_ref()).is_some_and(|d| d.tabs.iter().any(|t| t.1 == to) || d.nav.iter().any(|n| n.to == to)) {
                        self.replace(&to)
                    } else {
                        self.open(&to)
                    }
                }
                Some(Hit::Line(i)) => {
                    let was = self.page().and_then(|p| p.sel) == Some(i);
                    if let Some(p) = self.page_mut() {
                        p.sel = Some(i);
                    }
                    if m == Mouse::Right {
                        self.menu();
                    } else if was {
                        self.enter();
                    }
                }
                _ => {}
            },
        }
    }

    /// To the next thing to choose, or on by a line when it is farther than the screen.
    fn step(&mut self, down: bool) {
        let h = self.body();
        let beside = self.beside();
        let Some(p) = self.page_mut() else { return };
        if beside {
            let mut all: Vec<usize> = p.side.iter().filter_map(|l| l.item).collect();
            all.dedup();
            let at = all.iter().position(|i| Some(*i) == p.sel).unwrap_or(0);
            let to = if down { (at + 1).min(all.len() - 1) } else { at.saturating_sub(1) };
            p.sel = Some(all[to]);
            if !p.doc.as_ref().is_some_and(|d| d.side_left) {
                let l = p.side.iter().position(|l| l.has(all[to])).unwrap_or(0);
                p.top = p.top.clamp((l + 2).saturating_sub(h), l.max(1) - 1);
            }
            return;
        }
        let n = p.lines.len();
        let end = (p.top + h).min(n);
        let cur = p.sel.filter(|i| p.lines[p.top.min(n)..end].iter().any(|l| l.has(*i)));
        let next = match cur {
            Some(i) => {
                let at = p.order.iter().position(|x| *x == i).unwrap_or(0);
                if down { p.order.get(at + 1) } else { at.checked_sub(1).and_then(|a| p.order.get(a)) }.copied()
            }
            None if down => (p.top..end).find_map(|l| p.lines[l].item),
            None => (p.top..end).rev().find_map(|l| p.lines[l].item),
        };
        let next = next.and_then(|i| Some((i, if down { p.lines.iter().position(|l| l.has(i)) } else { p.lines.iter().rposition(|l| l.has(i)) }?)));
        // a long one (a comment) is read to its end before the next is chosen
        let rest = cur.is_some_and(|i| if down { p.lines.get(end).is_some_and(|l| l.has(i)) } else { p.top > 0 && p.lines[p.top - 1].has(i) });
        match next {
            Some((i, l)) if !rest && l + 1 >= p.top.saturating_sub(2) && l < end + 2 => {
                p.sel = Some(i);
                let first = p.lines.iter().position(|x| x.has(i)).unwrap_or(l);
                let last = p.lines.iter().rposition(|x| x.has(i)).unwrap_or(l);
                if down && last + 1 >= end {
                    p.top = (last + 2).saturating_sub(h).min(first).min(n.saturating_sub(h));
                } else if !down && first < p.top + 1 {
                    p.top = first.saturating_sub(1).max((last + 1).saturating_sub(h));
                }
                if !down && p.order.first() == Some(&i) && first < h {
                    p.top = 0;
                }
            }
            _ => self.scroll(if down { 2 } else { -2 }),
        }
        self.near_end();
    }

    fn scroll(&mut self, by: isize) {
        let h = self.body();
        if let Some(p) = self.page_mut() {
            p.top = p.top.saturating_add_signed(by).min(p.high().saturating_sub(h));
        }
        self.near_end();
    }

    fn end(&mut self, last: bool) {
        let h = self.body();
        if let Some(p) = self.page_mut() {
            p.top = if last { p.high().saturating_sub(h) } else { 0 };
            p.sel = if last { p.lines.iter().rev().find_map(|l| l.item) } else { p.lines.iter().find_map(|l| l.item) };
        }
        self.near_end();
    }

    fn near_end(&mut self) {
        let h = self.body();
        if self.page().is_some_and(|p| p.top + 2 * h >= p.lines.len()) {
            self.load_more();
        }
    }

    fn mark(&mut self, down: bool) {
        let Some(p) = self.page_mut() else { return };
        let Some(d) = &p.doc else { return };
        let marked = |l: &Line| l.item.filter(|i| d.items[*i].mark);
        let at = p.sel.and_then(|i| p.lines.iter().position(|l| l.item == Some(i))).unwrap_or(p.top);
        let cur = p.lines.get(at).and_then(|l| l.item);
        let hit = if down {
            (at..p.lines.len()).find(|l| marked(&p.lines[*l]).is_some_and(|i| Some(i) != cur))
        } else {
            (0..at).rev().find(|l| marked(&p.lines[*l]).is_some_and(|i| Some(i) != cur))
        };
        let Some(l) = hit else { return self.near_end() };
        let i = p.lines[l].item;
        p.sel = i;
        p.top = p.lines.iter().position(|x| x.item == i).unwrap_or(l).saturating_sub(1);
        self.scroll(0);
    }

    /// The next line with the words looked for.
    fn look(&mut self, down: bool, first: bool) {
        let (what, h) = (self.find.to_lowercase(), self.body());
        if what.is_empty() {
            return;
        }
        let Some(p) = self.page_mut() else { return };
        let has = |l: &Line| l.spans.iter().map(|s| s.text.as_str()).collect::<String>().to_lowercase().contains(&what);
        let n = p.lines.len();
        let from = p
            .sel
            .filter(|_| !first)
            .and_then(|i| p.lines.iter().position(|l| l.item == Some(i) && has(l)))
            .filter(|l| (p.top..p.top + h).contains(l))
            .unwrap_or(if first { p.top } else { p.top + h / 4 });
        let hit = (0..n).map(|d| if down { (from + d + usize::from(!first)) % n } else { (from + 2 * n - d - 1) % n }).find(|l| has(&p.lines[*l]));
        match hit {
            Some(l) => {
                p.top = l.saturating_sub(h / 4).min(n.saturating_sub(h));
                p.sel = p.lines[l].item.or(p.sel);
            }
            None => {
                let s = std::mem::take(&mut self.find);
                self.say(format!("{s} is not on this page"), true);
            }
        }
    }

    // ------------------------------------------------------------ drawing

    fn head(&self) -> usize {
        let d = self.page().and_then(|p| p.doc.as_ref());
        3 + usize::from(self.tabs.len() > 1) + usize::from(d.is_some_and(|d| d.tabs.len() > 1)) + usize::from(self.nav_row())
    }

    /// The menu of a page is a line over it when there is no room beside.
    fn nav_row(&self) -> bool {
        self.size.0 < WIDE && self.page().and_then(|p| p.doc.as_ref()).is_some_and(|d| !d.nav.is_empty() && !d.nav_quiet)
    }

    fn place(&self) -> Place {
        let w = self.size.0;
        let d = self.page().and_then(|p| p.doc.as_ref());
        let all = w.saturating_sub(4).max(20);
        match d.filter(|d| w >= WIDE && !d.side.is_empty()) {
            Some(d) => {
                let side = if d.nav.is_empty() && w >= 120 { 36 } else { 30 };
                let main = all.saturating_sub(side + 4).min(140);
                let x = (w - main - side - 4) / 2;
                let (x, side_x) = if d.side_left { (x + side + 4, x) } else { (x, x + main + 4) };
                Place { x, w: main, side_x, side_w: side }
            }
            None => {
                let main = all.min(150);
                Place { x: (w.saturating_sub(main) / 2).max(2), w: main, side_x: 0, side_w: 0 }
            }
        }
    }

    /// Rows of the page itself.
    fn body(&self) -> usize {
        usize::from(self.size.1).saturating_sub(self.head() + 1).max(1)
    }

    fn style(&self) -> Style {
        if self.tiles.is_some() { self.config.style } else { self.config.style.fallback() }
    }

    fn lay(&mut self) {
        let (at, h) = (self.place(), self.body() as u16);
        let w = at.w;
        let (seen, cell) = (self.seen, self.cell);
        let Some(p) = self.pages.get_mut(self.here) else { return };
        let Some(d) = &p.doc else { return };
        let want = (w, h, p.shift, p.fold, seen);
        if p.laid == Some(want) {
            return;
        }
        // (a line shown keeps its place when a picture above it comes)
        let anchor = p.lines.get(p.top).and_then(|l| l.item).and_then(|i| Some((i, p.top - p.lines.iter().position(|l| l.item == Some(i))?)));
        let pics = &self.pics;
        let room = Space { width: w, height: h.saturating_sub(2).clamp(4, 36), cell, shift: p.shift, fold: p.fold, size: &|s| pics.size(s) };
        p.lines = layout(&d.blocks, &room);
        p.side.clear();
        if at.side_w > 0 {
            p.side = layout(&d.side, &Space { width: at.side_w, ..room });
        } else if d.nav.is_empty() && !d.side.is_empty() {
            let side = layout(&d.side, &room);
            let main = std::mem::take(&mut p.lines);
            let (a, z) = if d.side_first { (side, main) } else { (main, side) };
            p.lines = a.into_iter().chain([Line::default()]).chain(z).collect();
        }
        let mut had = std::collections::HashSet::new();
        p.order = p.lines.iter().flat_map(|l| std::iter::once(l.item).chain(l.also.iter().map(|a| a.1))).flatten().filter(|i| had.insert(*i)).collect();
        if let Some((i, off)) = anchor.filter(|_| p.top > 0 && p.laid.is_some())
            && let Some(l) = p.lines.iter().position(|l| l.item == Some(i))
        {
            p.top = l + off;
        }
        // (an empty line inside a comment is the comment's too)
        let mut last: Option<(usize, usize)> = None;
        for i in 0..p.lines.len() {
            let Some(item) = p.lines[i].item else { continue };
            if let Some((_, from)) = last.filter(|l| l.0 == item) {
                p.lines[from + 1..i].iter_mut().filter(|l| l.item.is_none()).for_each(|l| l.item = Some(item));
            }
            last = Some((item, i));
        }
        p.laid = Some(want);
        p.top = p.top.min(p.high().saturating_sub(usize::from(h)));
        for (b_, _) in d.blocks.iter().chain(&d.side) {
            pictures(b_, &mut |src| self.pics.want(src));
        }
        self.near_end();
    }

    fn draw(&mut self) {
        self.dirty = false;
        let Ok(size) = underlay::term::size() else { return };
        let mut out: Vec<u8> = b"\x1b[?2026h".to_vec();
        if (size.cols, size.rows) != self.size {
            self.size = (size.cols, size.rows);
            if let Some(cell) = size.cell {
                self.cell = cell;
            }
            self.drawn.clear();
            if let Some(t) = &mut self.tiles {
                t.forget(&mut out);
            }
            out.extend_from_slice(b"\x1b[0m\x1b[2J");
        }
        let (rows, pics, ahead) = self.compose();
        self.drawn.resize(rows.len(), String::new());
        for (y, r) in rows.iter().enumerate() {
            if self.drawn[y] != *r {
                let _ = write!(out, "\x1b[{};1H{r}\x1b[0m\x1b[K", y + 1);
            }
        }
        self.drawn = rows;
        if let Some(t) = &mut self.tiles {
            t.begin();
            for (key, f, x, y, p, skip, shown) in &pics {
                if let Some(size) = f.size
                    && !t.place(&mut out, key, size, f.layer.as_deref(), *x, *y, p.1, p.2, *skip, *shown)
                {
                    self.pics.lost(p);
                    self.dirty = true;
                }
            }
            for (key, id, f) in &ahead {
                if let Some(l) = &f.layer {
                    t.load(&mut out, key, l, id.1, id.2);
                }
            }
            t.end(&mut out, !matches!(self.over, Over::None));
            // (after all: one may be on the screen twice)
            pics.iter().map(|p| &p.4).chain(ahead.iter().map(|a| &a.1)).for_each(|id| self.pics.sent(id));
        }
        let title = self.page().and_then(|p| p.doc.as_ref()).map_or("underhub", |d| d.title.as_str());
        let _ = write!(out, "\x1b]2;{}\x07\x1b[?2026l", title.replace(char::is_control, ""));
        let mut so = std::io::stdout().lock();
        let _ = so.write_all(&out).and_then(|()| so.flush());
    }

    /// Only what moves has moved: just that is sent. False when all must be drawn.
    fn draw_moves(&mut self) -> bool {
        let Some(t) = &mut self.tiles else { return false };
        if !matches!(self.over, Over::None) {
            return false;
        }
        let mut news = Vec::new();
        for (i, m) in self.movers.iter().enumerate() {
            match self.pics.now(&m.src, m.cols, m.rows, m.style, self.cell) {
                Some((f, n)) if n != m.nth && f.size.is_some() && m.style == Style::Image => news.push((i, f, n)),
                Some((_, n)) if n == m.nth => {}
                _ => return false,
            }
        }
        // (one that has just begun is not among them yet)
        if news.is_empty() {
            return false;
        }
        let mut out: Vec<u8> = b"\x1b[?2026h".to_vec();
        for (i, f, n) in news {
            let m = &mut self.movers[i];
            let name = |n: u64| format!("{}{n}|{}", crate::tiles::MOVES, m.key);
            if let Some(size) = f.size {
                t.instead(&name(m.nth));
                t.place(&mut out, &name(n), size, f.layer.as_deref(), m.x, m.y, m.cols, m.rows, m.skip, m.shown);
                t.end(&mut out, false);
                self.pics.sent(&(m.src.clone(), m.cols, m.rows, m.style, self.cell));
            }
            m.nth = n;
        }
        out.extend_from_slice(b"\x1b[?2026l");
        let mut so = std::io::stdout().lock();
        let _ = so.write_all(&out).and_then(|()| so.flush());
        true
    }

    /// The screen's rows, and the pictures on it.
    #[allow(clippy::type_complexity)]
    fn compose(&mut self) -> (Vec<String>, Vec<(String, Drawn, u16, u16, PicKey, u16, u16)>, Vec<(String, PicKey, Drawn)>) {
        self.lay();
        self.spots.clear();
        self.movers.clear();
        let (w, h) = (usize::from(self.size.0), usize::from(self.size.1));
        let mut rows: Vec<Vec<Span>> = Vec::with_capacity(h);
        let route = self.page().map(|p| p.route.clone()).unwrap_or_default();
        let (head, body, at) = (self.head(), self.body(), self.place());
        let page = self.pages.get(self.here);
        let doc = page.and_then(|p| p.doc.as_ref());

        if self.tabs.len() > 1 {
            let (line, spots) = self.tab_line(w);
            rows.push(line);
            self.spots.extend(spots);
        }

        // the bar: where one is, the search, what is new, oneself
        let me = self.client.me.to_string();
        let mut left =
            vec![t(" "), c(format!(" {} ", icon::MENU), WHITE).on(BUTTON).to("bar:menu"), t("  "), c(icon::MARK.to_string(), WHITE).to("/"), t("  ")];
        let repo = repo_of(&route);
        if let Some((o, r)) = repo.split_once('/') {
            left.extend([t(o).to(format!("/{o}")), grey(" / "), b(r).to(format!("/{repo}"))]);
        } else {
            left.push(b(doc.map_or_else(|| crate::gh::dec(route.trim_start_matches('/')), |d| d.title.clone())));
        }
        if page.is_some_and(|p| p.loading) {
            left.push(c(format!("  {}", icon::SYNC), YELLOW));
        }
        let mut right = Vec::new();
        if w >= 90 {
            right.extend([c(format!(" {} Type ", icon::SEARCH), GREY).on(PAGE).to("bar:go"), c("/", WHITE).on(BUTTON).to("bar:go")]);
            right.extend([c(format!("{:<22}", " to search"), GREY).on(PAGE).to("bar:go"), t("  ")]);
        }
        right.extend([c(format!(" {} {} ", icon::PLUS, icon::DOWN), GREY).on(BUTTON).to("bar:new"), t("  ")]);
        for (i, to) in [(icon::ISSUE, "/issues"), (icon::PULL, "/pulls"), (icon::REPO, "/repositories")] {
            right.extend([c(format!("{i} "), GREY).to(to), t(" ")]);
        }
        let new = if self.unread > 0 { format!(" {}{}", self.unread, if self.unread >= 50 { "+" } else { "" }) } else { String::new() };
        right.push(c(format!("{}{new}", icon::INBOX), if self.unread > 0 { BLUE } else { GREY }).to("/notifications"));
        right.extend([t("  "), mug(&format!("https://github.com/{me}.png?size=80#round"), format!("/{me}")), t(" ")]);
        let room = w.saturating_sub(width(&right));
        let mut bar = cut(&left, room);
        bar.push(t(" ".repeat(room.saturating_sub(width(&bar)))));
        bar.extend(right);
        rows.push(bar);

        // its tabs, and the line under them
        let mut under = (0, 0);
        if let Some(d) = doc.filter(|d| d.tabs.len() > 1) {
            let all: Vec<Vec<Span>> = d
                .tabs
                .iter()
                .enumerate()
                .map(|(i, (name, _, n))| {
                    let mut s = tab_icon(name).map_or(vec![], |x| vec![grey(format!("{x} "))]);
                    s.push(if i == d.tab { b(name.clone()) } else { t(name.clone()) });
                    s.extend([t(if n.is_empty() { "" } else { " " }), count(n), t("   ")]);
                    s
                })
                .collect();
            // the page's own tab is always on the screen
            let upto: usize = all.iter().take(d.tab + 1).map(|s| width(s)).sum();
            let mut from = 0;
            while upto.saturating_sub(all[..from].iter().map(|s| width(s)).sum::<usize>()) + 4 > w && from < d.tab {
                from += 1;
            }
            let mut line = vec![if from > 0 { grey("‹ ") } else { t("  ") }];
            let mut x = 2;
            for (i, s) in all.into_iter().enumerate().skip(from) {
                let wide = width(&s) as u16;
                self.spots.push(Spot { row: rows.len() as u16, from: x, to: x + wide - 3, what: Hit::Go(d.tabs[i].1.clone()) });
                if i == d.tab {
                    under = (usize::from(x) - 1, usize::from(wide) - 1);
                }
                x += wide;
                line.extend(s);
            }
            rows.push(line);
        }
        let n = under.1.min(w.saturating_sub(under.0));
        rows.push(vec![c("─".repeat(under.0), FAINT), c("━".repeat(n), HERE), c("─".repeat(w.saturating_sub(under.0 + n)), FAINT)]);
        if let Some(d) = doc.filter(|_| self.nav_row()) {
            let mut line = vec![t("  ")];
            let from = d.nav.iter().position(|n| n.here).unwrap_or(0).saturating_sub(1);
            for n in d.nav.iter().skip(from).filter(|n| !n.to.is_empty()) {
                line.extend([if n.here { c(format!(" {} ", n.name), WHITE).on(BUTTON) } else { grey(format!(" {} ", n.name)) }.to(n.to.clone()), t(" ")]);
            }
            rows.push(line);
        }
        let bars = rows.len();
        rows.push(vec![]);

        // the page, and what stands beside it
        let mut shown: Vec<(Shown, u16, u16, usize)> = Vec::new();
        let find = self.find.to_lowercase();
        match page {
            Some(p) if p.doc.is_some() => {
                let d = p.doc.as_ref().expect("looked at");
                let mut put = |row: &mut Vec<Span>, l: Option<&Line>, x0: u16, y: u16, spots: &mut Vec<Spot>| {
                    let have = width(row) as u16;
                    let Some(l) = l else { return };
                    // a comment is shown chosen by its edge, a line by its ground too
                    let on = p.sel.filter(|i| l.has(*i));
                    let mut parts: Vec<(u16, Option<usize>)> = std::iter::once((0, l.item)).chain(l.also.iter().copied()).collect();
                    parts.push((at.w, None));
                    let first = on.is_some() && on == l.item;
                    row.push(t(" ".repeat(usize::from(x0.saturating_sub(have + 2)))));
                    row.push(if first { c("▌ ", BLUE) } else { t("  ") });
                    for w in parts.windows(2) {
                        if let Some(i) = w[0].1 {
                            spots.push(Spot { row: y, from: x0 + w[0].0 - if w[0].0 == 0 { 2 } else { 0 }, to: x0 + w[1].0, what: Hit::Line(i) });
                        }
                    }
                    let tint = on.and_then(|i| d.items.get(i)).is_some_and(|i| !i.mark);
                    let mut x = 0;
                    for mut s in if find.is_empty() { l.spans.clone() } else { found_in(&l.spans, &find) } {
                        if tint && l.item_at(x) == on && s.look.bg.is_none() {
                            s.look.bg = Some(CHOSEN);
                        }
                        x += s.text.width() as u16;
                        row.push(s);
                    }
                    for pic in &l.pics {
                        match shown.iter_mut().rev().find(|(q, qx, qy, n)| q.src == pic.src && *qx == x0 + pic.col && *qy + *n as u16 == y) {
                            Some((q, _, _, n)) if q.row + *n as u16 == pic.row && q.rows == pic.rows => *n += 1,
                            _ => shown.push((pic.clone(), x0 + pic.col, y, 1)),
                        }
                    }
                };
                for i in 0..body {
                    let y = rows.len() as u16;
                    let mut row = Vec::new();
                    let main = p.lines.get(p.top + i);
                    if d.side_left && at.side_w > 0 {
                        put(&mut row, p.side.get(i), at.side_x, y, &mut self.spots);
                    }
                    put(&mut row, main, at.x, y, &mut self.spots);
                    if !d.side_left && at.side_w > 0 {
                        put(&mut row, p.side.get(p.top + i), at.side_x, y, &mut self.spots);
                    }
                    rows.push(row);
                }
            }
            Some(p) if !p.wrong.is_empty() => {
                rows.push(vec![t("  "), c(p.wrong.clone(), RED)]);
                rows.push(vec![t("  "), grey("ctrl-r asks again, esc goes back, o opens it in the browser")]);
            }
            _ => rows.push(vec![t("  "), grey("asking GitHub…")]),
        }
        rows.resize(h.saturating_sub(1).max(head), vec![]);
        rows.truncate(h.saturating_sub(1));
        rows.push(self.foot(w));
        // links, and the faces among them
        for (y, r) in rows.iter().enumerate() {
            let mut x = 0;
            for s in r {
                let n = s.text.width() as u16;
                if let Some(l) = &s.link {
                    let (face, to) = split_face(l);
                    if !to.is_empty() {
                        self.spots.push(Spot { row: y as u16, from: x, to: x + n, what: Hit::Go(to.into()) });
                    }
                    if let Some(src) = face.filter(|_| n > 0) {
                        self.pics.want(src);
                        shown.push((Shown { src: src.into(), col: 0, cols: n, rows: 1, row: 0 }, x, y as u16, 1));
                    }
                }
                x += n;
            }
        }

        // pictures: their text goes into the rows, their layer under it
        let style = self.style();
        let mut pics = Vec::new();
        let hidden = !matches!(self.over, Over::None);
        let mut times: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
        let cell = self.cell;
        let key_of = |p: &Shown| {
            let small = p.rows <= 6 && p.cols <= 12 || p.rows == 1;
            (p.src.clone(), p.cols, p.rows, if small && style.has_layer() { Style::Image } else { style }, cell)
        };
        let name_of = |k: &PicKey, nth: u32| format!("{}|{}x{}|{}|{nth}|{:?}", k.0, k.1, k.2, k.3.name(), k.4);
        for (p, x0, y, n) in shown {
            let id = key_of(&p);
            let style = id.3;
            let (f, moment) = match self.pics.moment(&p.src, p.cols, p.rows, style, cell) {
                Some((f, n)) => (f, Some(n)),
                None if self.focus && self.pics.starts(&id) => continue,
                None => match self.pics.draw(id.clone()) {
                    Some(f) => (f, None),
                    None => continue,
                },
            };
            // (nothing to write where the picture is all there is)
            let blank = f.text.cells.iter().all(|c| *c == underlay::Cell::BLANK);
            for k in 0..if blank { 0 } else { n } {
                let Some(row) = rows.get_mut(usize::from(y) + k) else { break };
                let cells: Vec<Span> = (0..p.cols)
                    .map(|x| {
                        let q = f.text.cell(x, p.row + k as u16);
                        Span { text: q.ch.to_string(), look: Look { fg: q.fg, bg: q.bg, ..Look::default() }, link: None }
                    })
                    .collect();
                paste(row, usize::from(x0), cells);
            }
            if f.size.is_some() {
                // (one picture twice on the screen is two for the terminal)
                let nth = times.entry(p.src.clone()).or_default();
                *nth += 1;
                let key = name_of(&id, *nth);
                if let Some(nth) = moment {
                    let (src, key) = (p.src.clone(), key.clone());
                    self.movers.push(Mover { src, cols: p.cols, rows: p.rows, style, key, nth, x: x0, y, skip: p.row, shown: n as u16 });
                }
                let key = moment.map_or(key.clone(), |n| format!("{}{n}|{key}", crate::tiles::MOVES));
                pics.push((key, f, x0, y, id, p.row, n as u16));
            }
        }
        // the next screenful, for one who scrolls on
        let mut ahead = Vec::new();
        if let Some(p) = self.pages.get(self.here).filter(|p| p.doc.is_some()) {
            let here: std::collections::HashSet<&PicKey> = pics.iter().map(|p| &p.4).collect();
            for pic in p.lines.iter().skip(p.top + body).take(body).flat_map(|l| &l.pics) {
                let id = key_of(pic);
                if let Some(f) = self.pics.soon(id.clone(), false).filter(|_| !here.contains(&id) && ahead.iter().all(|a: &(_, PicKey, _)| a.1 != id)) {
                    ahead.push((name_of(&id, 1), id, f));
                }
            }
        }
        self.pics.drawn();
        if hidden {
            // (a box's colour does not cover a picture: those under it go)
            let (top, left, high, wide) = self.cover(&mut rows, w, h);
            pics.retain(|(_, _, x, y, p, _, n)| {
                let (x, y) = (usize::from(*x), usize::from(*y));
                x >= left + wide || x + usize::from(p.1) <= left || y >= top + high || y + usize::from(*n) <= top
            });
        }
        let last = rows.len() - 1;
        let icons = self.config.icons != Some(false);
        let rows = rows.iter().enumerate().map(|(y, r)| {
            let mut r = cut(r, w);
            r.push(t(" ".repeat(w.saturating_sub(width(&r)))));
            ansi(&r, if self.config.github { Ground::GitHub(if y < bars || y == last { BAR } else { PAGE }) } else { Ground::Own(self.ground) }, icons)
        });
        (rows.collect(), pics, ahead)
    }

    /// The menu or form over the page; its place.
    fn cover(&mut self, rows: &mut [Vec<Span>], w: usize, h: usize) -> (usize, usize, usize, usize) {
        let room = h.saturating_sub(4);
        let wide = match &self.over {
            Over::Form(_) => w.saturating_sub(6).min(110),
            Over::Go { .. } | Over::Choose { .. } | Over::Help | Over::Find(_) => w.saturating_sub(6).min(90),
            _ => w.saturating_sub(6).min(70),
        };
        let lines = self.over.lines(wide.saturating_sub(4), room.saturating_sub(2));
        let left = (w - wide.min(w)) / 2;
        let top = if matches!(self.over, Over::Go { .. } | Over::Choose { .. } | Over::Find(_)) { 2 } else { (h.saturating_sub(lines.len() + 2)) / 3 };
        let bg = self.config.github.then_some(HEAD);
        let line = |mid: Vec<Span>, l: &str, r: &str| {
            let mut s = vec![c(l, GREY)];
            let n = width(&mid);
            s.extend(mid);
            s.push(t(" ".repeat((wide - 2).saturating_sub(n))));
            s.push(c(r, GREY));
            s.into_iter()
                .map(|mut s| {
                    s.look.bg = s.look.bg.or(bg);
                    s
                })
                .collect::<Vec<_>>()
        };
        let edge = |a: &str, z: &str| line(vec![c("─".repeat(wide.saturating_sub(2)), GREY)], a, z);
        let from = match &self.over {
            Over::Menu { acts, sel, .. } => (sel + 1).saturating_sub(room.saturating_sub(5).max(1)).min(acts.len()),
            _ => 0,
        };
        let mut all = vec![edge("╭", "╮")];
        self.spots.clear();
        for (i, l) in lines.into_iter().enumerate() {
            if i >= 2 && matches!(self.over, Over::Menu { .. } | Over::Go { .. } | Over::Choose { .. }) {
                self.spots.push(Spot { row: (top + i + 1) as u16, from: left as u16, to: (left + wide) as u16, what: Hit::Over(i - 2 + from) });
            }
            let mut mid = vec![t(" ")];
            mid.extend(l);
            all.push(line(mid, "│", "│"));
        }
        all.push(edge("╰", "╯"));
        let high = all.len();
        for (i, l) in all.into_iter().enumerate() {
            if let Some(r) = rows.get_mut(top + i) {
                paste(r, left, l);
            }
        }
        (top, left, high, wide)
    }

    fn foot(&self, w: usize) -> Vec<Span> {
        if let Some((s, bad, _)) = &self.note {
            return vec![t("  "), c(s.clone(), if *bad { RED } else { GREEN })];
        }
        let mut left = vec![t("  ")];
        let (item, page) = self.acts();
        let mut used = Vec::new();
        for a in item.iter().chain(&page) {
            if matches!(a.key, ' ' | '\n') || used.contains(&a.key) || a.key.is_uppercase() {
                continue;
            }
            used.push(a.key);
            left.push(c(a.key.to_string(), YELLOW));
            left.push(grey(format!(" {}  ", a.label.trim_end_matches('…'))));
        }
        let Some(p) = self.page() else { return left };
        let n = p.lines.len();
        let place = if p.more {
            "more…".into()
        } else if n > self.body() {
            format!("{}%", (p.top + self.body()).min(n) * 100 / n.max(1))
        } else {
            String::new()
        };
        let right = vec![grey(format!("{place}  ")), c("/", YELLOW), grey(" go  "), c(".", YELLOW), grey(" all actions  "), c("?", YELLOW), grey(" keys ")];
        let room = w.saturating_sub(width(&right) + 1);
        let mut l = cut(&left, room);
        l.push(t(" ".repeat(room.saturating_sub(width(&l)) + 1)));
        l.extend(right);
        l
    }

    // ------------------------------------------------------------ the loop

    pub fn run(&mut self) {
        while !self.quit && !crate::wake::ENDED.load(Relaxed) {
            while let Ok(m) = self.rx.try_recv() {
                self.take(m);
            }
            let (came, sizes) = self.pics.poll();
            self.dirty |= came;
            self.seen += u64::from(sizes);
            // (what a page took to load goes back to the system)
            if self.trim.is_some_and(|t| t.elapsed() > Duration::from_secs(1)) {
                self.trim = None;
                #[cfg(target_env = "gnu")]
                // SAFETY: gives back free memory, nothing else
                unsafe {
                    libc::malloc_trim(0);
                }
            }
            if self.note.as_ref().is_some_and(|n| n.2.elapsed() > Duration::from_secs(6)) {
                self.note = None;
                self.dirty = true;
            }
            if self.asked_inbox.elapsed() > POLL && self.focus {
                self.asked_inbox = Instant::now();
                self.ask_inbox();
            }
            // a run in progress is looked at again
            // (not behind a menu: nor is it waited for then, or the time that
            // has passed would wake the loop over and over)
            let again = self
                .page()
                .filter(|p| !p.loading && !p.long && self.focus && matches!(self.over, Over::None))
                .and_then(|p| Some((p.doc.as_ref()?.again?, p.at)));
            if let Some((s, at)) = again
                && at.elapsed() > Duration::from_secs(s)
            {
                self.load(self.here);
            }
            if underlay::term::size().is_ok_and(|s| (s.cols, s.rows) != self.size) {
                self.dirty = true;
            }
            // what moves does so while somebody looks
            let moves = if self.focus { self.pics.play() } else { (false, None) };
            let size = underlay::term::size().is_ok_and(|s| (s.cols, s.rows) == self.size);
            self.dirty |= moves.0 && !(size && !self.dirty && self.draw_moves());
            if self.dirty {
                self.draw();
            }
            // sleep until a key, news, or what is due next
            let mut wait = if self.focus { POLL.saturating_sub(self.asked_inbox.elapsed()) } else { Duration::from_secs(3600) };
            if let Some(n) = &self.note {
                wait = wait.min(Duration::from_secs(6).saturating_sub(n.2.elapsed()));
            }
            if let Some((s, at)) = again {
                wait = wait.min(Duration::from_secs(s).saturating_sub(at.elapsed()));
            }
            if let Some(t) = self.trim {
                wait = wait.min(Duration::from_secs(1).saturating_sub(t.elapsed()));
            }
            if let Some(w) = self.go_ahead() {
                wait = wait.min(w);
            }
            if let Some(w) = moves.1 {
                wait = wait.min(w.saturating_sub(Duration::from_millis(20)));
            }
            for k in keys(wait + Duration::from_millis(20)) {
                if let Key::Mouse(Mouse::Move, x, y) = k {
                    self.hover(x, y);
                    continue;
                }
                self.key(k);
                let to = self.page().and_then(|p| p.sel).filter(|i| self.visible(*i)).and_then(|i| self.link_of(i));
                self.aim_at(to);
            }
        }
        self.config.save();
    }
}

/// The page that waits for the answer `id`, in whatever tab.
fn page_of<'a>(pages: &'a mut [Page], tabs: &'a mut [Tab], id: u64) -> Option<&'a mut Page> {
    pages.iter_mut().chain(tabs.iter_mut().flat_map(|t| &mut t.pages)).find(|p| p.id == id)
}

/// What a tab says of its page: a sign, and its title without the owner.
fn tab_name(p: &Page) -> (char, String) {
    let (parts, _) = pages::parts(&p.route);
    let sign = match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        _ if p.loading && p.doc.is_none() => icon::SYNC,
        [] => icon::HOME,
        ["issues", ..] | [_, _, "issues", ..] => icon::ISSUE,
        ["pulls", ..] | [_, _, "pull" | "pulls" | "compare", ..] => icon::PULL,
        [_, _, "discussions", ..] => icon::TALK,
        [_, _, "actions", ..] => icon::PLAY,
        [_, _, "releases" | "tags", ..] => icon::TAG,
        [_, _, "blob" | "tree" | "blame" | "commit" | "commits", ..] => icon::CODE,
        [_, _, "wiki", ..] => icon::BOOK,
        [_, _, "security", ..] => icon::SHIELD,
        [_, _, "settings", ..] | ["settings", ..] => icon::GEAR,
        ["notifications", ..] => icon::INBOX,
        ["stars", ..] => icon::STAR,
        ["gists" | "gist", ..] => icon::GIST,
        ["search", ..] => icon::SEARCH,
        ["explore" | "trending" | "topics", ..] => icon::TELESCOPE,
        [_] if TOP.iter().all(|t| t.1 != p.route) => icon::PEOPLE,
        _ => icon::REPO,
    };
    let title = p.doc.as_ref().map(|d| d.title.clone()).filter(|t| !t.is_empty());
    let title = title.unwrap_or_else(|| if parts.is_empty() { "Home".into() } else { crate::gh::dec(p.route.trim_start_matches('/')) });
    let repo = repo_of(&p.route);
    let short = repo.split_once('/').and_then(|(o, _)| title.strip_prefix(o)?.strip_prefix('/')).map(str::to_string);
    (sign, pages::first_line(&short.unwrap_or(title)).to_string())
}

/// A free name in a folder: `x.tar`, `x-2.tar`…
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let (a, z) = match name.split_once('.') {
        Some((a, z)) if !a.is_empty() => (a.to_string(), format!(".{z}")),
        _ => (name.to_string(), String::new()),
    };
    (1..).map(|n| if n == 1 { dir.join(name) } else { dir.join(format!("{a}-{n}{z}")) }).find(|p| !p.exists()).expect("numbers do not end")
}

fn found(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}

/// git without questions: a password cannot be typed here.
fn git(dir: Option<&Path>, args: &[&str]) -> Result<(), String> {
    let mut c = std::process::Command::new("git");
    if let Some(d) = dir {
        c.arg("-C").arg(d);
    }
    let out = c
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let words = String::from_utf8_lossy(&out.stderr);
    Err(words.lines().rfind(|l| l.starts_with("fatal") || l.starts_with("error")).or_else(|| words.lines().last()).unwrap_or("git failed").to_string())
}

/// `cells` over what a row has from column `at`.
fn paste(row: &mut Vec<Span>, at: usize, cells: Vec<Span>) {
    let wide = width(&cells);
    let total = width(row);
    let mut out = Vec::new();
    let mut x = 0;
    let mut rest = Vec::new();
    for s in row.drain(..) {
        for ch in s.text.chars() {
            let n = ch.to_string().width();
            let to = if x + n <= at {
                &mut out
            } else if x >= at + wide {
                &mut rest
            } else {
                x += n;
                continue;
            };
            match to.last_mut() {
                Some(l @ Span { .. }) if l.look == s.look && l.link == s.link => l.text.push(ch),
                _ => to.push(Span { text: ch.to_string(), ..s.clone() }),
            }
            x += n;
        }
    }
    let have = width(&out);
    out.push(t(" ".repeat(at.saturating_sub(have))));
    out.extend(cells);
    let gap = total.saturating_sub(at + wide).saturating_sub(width(&rest));
    out.push(t(" ".repeat(if rest.is_empty() { 0 } else { gap })));
    out.extend(rest);
    *row = out;
}

/// Every place of `what` marked.
fn found_in(spans: &[Span], what: &str) -> Vec<Span> {
    let text: String = spans.iter().map(|s| s.text.as_str()).collect();
    let low = text.to_lowercase();
    if low.len() != text.len() {
        return spans.to_vec();
    }
    let hits: Vec<usize> = low.match_indices(what).map(|(i, _)| i).collect();
    let mut out: Vec<Span> = Vec::new();
    let mut at = 0;
    for s in spans {
        for ch in s.text.chars() {
            let on = hits.iter().any(|h| (*h..h + what.len()).contains(&at));
            let look = if on { Look { fg: Some([20, 20, 20]), bg: Some([227, 179, 65]), ..s.look } } else { s.look };
            match out.last_mut() {
                Some(l) if l.look == look && l.link == s.link => l.text.push(ch),
                _ => out.push(Span { text: ch.to_string(), look, link: s.link.clone() }),
            }
            at += ch.len_utf8();
        }
    }
    out
}

/// Whose colours the screen has.
#[derive(Clone, Copy)]
enum Ground {
    /// GitHub's, on this one.
    GitHub(Rgb),
    /// The terminal's, whose background is this.
    Own(Rgb),
}

impl Ground {
    /// What a look becomes. On the terminal's own ground GitHub's greys are
    /// shades of that ground, and its plain text is the terminal's.
    fn of(self, l: Look) -> (Option<Rgb>, Option<Rgb>) {
        let own = match self {
            Ground::GitHub(g) => return (l.fg.or(Some(WHITE)), l.bg.or(Some(g))),
            Ground::Own(own) => own,
        };
        let light = own.iter().map(|c| u32::from(*c)).sum::<u32>() > 382;
        let to = if light { 0 } else { 255 };
        let shade = |k: i32| Some(own.map(|c| (i32::from(c) + (to - i32::from(c)) * k / 100) as u8));
        let (bg, plain) = match l.bg {
            None => (None, true),
            Some(PAGE | HEAD) => (shade(5), true),
            Some(CHOSEN) => (shade(9), true),
            Some(BUTTON) => (shade(13), true),
            Some(COUNT) => (shade(18), true),
            other => (other, false),
        };
        let fg = match l.fg {
            Some(WHITE) if plain => None,
            Some(GREY) if plain => shade(58),
            Some(FAINT) if plain => shade(25),
            other => other,
        };
        (fg, bg)
    }
}

/// Spans as escape codes, on the ground given; without `icons` with signs of any font.
fn ansi(spans: &[Span], ground: Ground, icons: bool) -> String {
    let mut out = String::new();
    let mut last = None;
    for s in spans {
        if last != Some(s.look) {
            out.push_str("\x1b[0");
            for (on, code) in [(s.look.bold, ";1"), (s.look.italic, ";3"), (s.look.under, ";4"), (s.look.strike, ";9")] {
                if on {
                    out.push_str(code);
                }
            }
            let (fg, bg) = ground.of(s.look);
            if let Some([r, g, b]) = fg {
                out.push_str(&format!(";38;2;{r};{g};{b}"));
            }
            if let Some([r, g, b]) = bg {
                out.push_str(&format!(";48;2;{r};{g};{b}"));
            }
            out.push('m');
            last = Some(s.look);
        }
        // (nothing of the net's text steers the terminal, whatever way it came)
        if icons {
            out.extend(s.text.chars().filter(|c| !c.is_control()));
        } else {
            out.extend(icon::plain(&s.text).chars().filter(|c| !c.is_control()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let c = Client::new("t", "http://127.0.0.1:9", false);
        let mut a = App::with(c, crate::probe::Graphics { transfer: None, cell: None, ground: None }, Config::none());
        a.size = (80, 20);
        a
    }

    fn page(a: &mut App, route: &str, d: Doc) {
        a.open(route);
        let id = a.pages[a.here].id;
        a.take(Msg::Page { id, fresh: true, doc: Ok(d) });
        a.lay();
    }

    fn rows(n: usize) -> Doc {
        let mut d = Doc::new("List");
        for i in 0..n {
            d.row(format!("/o/r{i}"), vec![t(format!("row {i}"))], vec![]);
        }
        d
    }

    #[test]
    fn one_goes_down_a_list_and_into_it_and_back() {
        let mut a = app();
        page(&mut a, "/x", rows(50));
        for _ in 0..30 {
            a.key(Key::Char('j'));
        }
        let p = a.page().unwrap();
        assert_eq!(p.sel, Some(29));
        assert!(a.visible(29) && p.top > 0);
        a.key(Key::Enter);
        assert_eq!(a.page().unwrap().route, "/o/r29");
        a.key(Key::Esc);
        assert_eq!((a.page().unwrap().route.as_str(), a.page().unwrap().sel), ("/x", Some(29)));
        for _ in 0..40 {
            a.key(Key::Up);
        }
        assert_eq!((a.page().unwrap().sel, a.page().unwrap().top), (Some(0), 0));
    }

    #[test]
    fn tabs_keep_their_place_and_load_behind() {
        let mut a = app();
        page(&mut a, "/x", rows(50));
        for _ in 0..5 {
            a.key(Key::Down);
        }
        assert_eq!(a.head(), 3);
        a.key(Key::CtrlO);
        assert_eq!((a.tabs.len(), a.tab, a.page().unwrap().route.as_str(), a.head()), (2, 0, "/x", 4));
        // its answer comes while another is shown
        let id = a.tabs[1].pages[0].id;
        a.take(Msg::Page { id, fresh: true, doc: Ok(rows(3)) });
        a.key(Key::Char('>'));
        assert_eq!((a.tab, a.page().unwrap().route.as_str(), a.page().unwrap().doc.as_ref().unwrap().items.len()), (1, "/o/r4", 3));
        page(&mut a, "/o/r4/issues", rows(2));
        a.key(Key::Alt(1));
        assert_eq!((a.page().unwrap().route.as_str(), a.page().unwrap().sel), ("/x", Some(4)));
        a.key(Key::TabBefore);
        a.key(Key::Esc);
        assert_eq!((a.tab, a.page().unwrap().route.as_str()), (1, "/o/r4"));
        // the mouse: the first tab, and closing the second by its cross
        let r = a.compose().0;
        assert_eq!(r.len(), 20);
        let at = |a: &App, f: &dyn Fn(&Hit) -> bool| a.spots.iter().find(|s| f(&s.what)).map(|s| (s.from + 1, s.row + 1)).unwrap();
        let (x, y) = at(&a, &|h| matches!(h, Hit::CloseTab(1)));
        a.key(Key::Mouse(Mouse::Left, x, y));
        assert_eq!((a.tabs.len(), a.tab, a.page().unwrap().route.as_str()), (1, 0, "/x"));
        a.key(Key::CtrlW);
        assert_eq!((a.tabs.len(), a.pages.len()), (1, 1));
        // a middle click on a row; closing one before the one shown
        a.compose();
        let (x, y) = at(&a, &|h| matches!(h, Hit::Line(2)));
        a.key(Key::Mouse(Mouse::Middle, x + 3, y));
        assert_eq!(a.tabs[1].pages[0].route, "/o/r2");
        a.key(Key::Char('>'));
        a.close_tab(0);
        assert_eq!((a.tabs.len(), a.tab, a.page().unwrap().route.as_str()), (1, 0, "/o/r2"));
        a.key(Key::CtrlT);
        assert!(a.tab == 1 && a.page().unwrap().route == "/" && matches!(a.over, Over::Go { .. }));
    }

    #[test]
    fn what_follows_a_change_happens_in_its_tab() {
        let mut a = app();
        page(&mut a, "/o/r/issues/new", rows(1));
        let tab = a.tabs[0].id;
        a.open_tab("/x", true);
        let mut c = call("POST", "repos/o/r/issues", Value::Null, "made");
        c.then = Then::Go("/o/r/issues/7".into());
        a.take(Msg::Sent { id: 0, tab, call: Box::new(c), form: false, answer: Ok(Value::Null) });
        assert_eq!((a.tab, a.page().unwrap().route.as_str()), (1, "/x"));
        a.key(Key::Char('<'));
        assert_eq!(a.page().unwrap().route, "/o/r/issues/7");
    }

    #[test]
    fn on_the_terminals_ground_nothing_has_githubs_greys() {
        let mut a = app();
        (a.config.github, a.ground) = (false, [36, 32, 27]);
        page(&mut a, "/x", rows(30));
        a.key(Key::Down);
        a.open_tab("/y", false);
        // the page, the line that goes anywhere, a menu, the keys
        for over in ["", "\x14", "+", "?"] {
            match over {
                "" => {}
                "\x14" => a.key(Key::CtrlT),
                k => a.key(Key::Char(k.chars().next().unwrap())),
            }
            let all = a.compose().0.concat();
            for [r, g, b] in [PAGE, BAR, HEAD, BUTTON, COUNT, CHOSEN, WHITE, GREY, FAINT] {
                assert!(!all.contains(&format!("8;2;{r};{g};{b}")), "{over:?} has {r} {g} {b}");
            }
            a.over = Over::None;
        }
        a.config.github = true;
        assert!(a.compose().0.concat().contains("48;2;13;17;23"));
    }

    #[test]
    fn many_tabs_fit_the_screen() {
        let mut a = app();
        page(&mut a, "/x", rows(5));
        for i in 0..14 {
            a.open_tab(&format!("/owner/a-long-name-of-a-repository-{i}/issues"), i == 13);
            for at in [0, a.tabs.len() / 2, a.tabs.len() - 1] {
                a.show_tab(at);
                for l in a.compose().0 {
                    let plain: String = crate::code::ansi(&l).into_iter().map(|s| s.text).collect();
                    assert!(plain.width() <= 80, "{plain}");
                }
                assert!(a.spots.iter().any(|s| matches!(s.what, Hit::Tab(i) if i == at)), "{at} is on the screen");
            }
        }
    }

    #[test]
    fn a_long_comment_is_read_before_the_next() {
        let mut a = app();
        let mut d = Doc::new("");
        for i in 0..3 {
            d.item(Item { anchor: format!("c{i}"), ..Item::default() });
            for k in 0..40 {
                d.put(Block::Row { left: vec![t(format!("{i}.{k}"))], right: vec![], indent: 0 });
            }
        }
        page(&mut a, "/x", d);
        a.key(Key::Down);
        a.key(Key::Down);
        assert_eq!((a.page().unwrap().sel, a.page().unwrap().top), (Some(0), 2));
        a.open("#c2");
        assert_eq!(a.page().unwrap().sel, Some(2));
        assert!(a.visible(2));
    }

    #[test]
    fn a_page_asked_again_keeps_what_was_chosen() {
        let mut a = app();
        page(&mut a, "/x", rows(10));
        for _ in 0..4 {
            a.key(Key::Down);
        }
        let mut d = Doc::new("");
        d.row("/new/one", vec![t("new")], vec![]);
        d.append(rows(10));
        let id = a.pages[0].id;
        a.take(Msg::Page { id, fresh: true, doc: Ok(d) });
        assert_eq!(a.page().unwrap().sel, Some(4));
        // an answer for a page left long ago changes nothing
        a.take(Msg::Page { id: 999, fresh: true, doc: Ok(rows(1)) });
        assert_eq!(a.page().unwrap().doc.as_ref().unwrap().items.len(), 11);
    }

    #[test]
    fn the_screen_is_never_wider_and_menus_lie_over_it() {
        let mut a = app();
        let mut d = rows(30);
        d.act('m', "merge…", Do::Menu(vec![act('s', "squash", Do::Go("/z".into()))]));
        page(&mut a, "/x", d);
        for over in [false, true] {
            if over {
                a.key(Key::Char('.'));
            }
            let r = a.compose().0;
            assert_eq!(r.len(), 20);
            for l in r {
                let plain: String = crate::code::ansi(&l).into_iter().map(|s| s.text).collect();
                assert!(plain.width() <= 80, "{plain}");
            }
        }
        a.key(Key::Char('m'));
        a.key(Key::Char('s'));
        assert_eq!(a.page().unwrap().route, "/z");
    }

    /// What a stand-in GitHub was asked, and the window that asked it.
    fn with_server(answers: Vec<(u16, &'static str)>, keys: &[Key]) -> (App, Vec<String>) {
        use std::io::Read as _;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut a = app();
        a.client = Client::new("secret", &format!("http://{}", l.local_addr().unwrap()), false);
        let n = answers.len();
        let t = std::thread::spawn(move || {
            let mut had = Vec::new();
            for (status, body) in answers {
                let (mut s, _) = l.accept().unwrap();
                let mut all = Vec::new();
                let mut b = [0; 4096];
                loop {
                    let n = s.read(&mut b).unwrap();
                    all.extend_from_slice(&b[..n]);
                    let text = String::from_utf8_lossy(&all).to_lowercase();
                    let Some(end) = text.find("\r\n\r\n") else { continue };
                    let long: usize = text.split("content-length: ").nth(1).and_then(|x| x.split("\r\n").next()?.parse().ok()).unwrap_or(0);
                    if all.len() >= end + 4 + long {
                        break;
                    }
                }
                write!(s, "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len())
                    .unwrap();
                had.push(String::from_utf8(all).unwrap());
            }
            had
        });
        let mut d = Doc::new("x");
        d.act('s', "star", Do::Call(call("PUT", "user/starred/o/r", Value::Null, "starred")));
        d.act('D', "delete", Do::Call(call("DELETE", "repos/o/r", Value::Null, "gone").ask("Delete it?").type_in("o/r")));
        d.act('e', "edit", form("Edit", vec![field("/title", "Title", Kind::Line).must()], call("PATCH", "repos/o/r/issues/1", serde_json::json!({}), "kept")));
        // (the page itself is not asked for: it is put there)
        let (tx, rx) = channel();
        a.pages.push(Page {
            id: 1,
            route: "/x".into(),
            doc: Some(d),
            wrong: String::new(),
            loading: false,
            more: false,
            long: false,
            lines: vec![],
            side: vec![],
            order: vec![],
            laid: None,
            sel: None,
            top: 0,
            shift: 0,
            fold: false,
            at: Instant::now(),
            anchor: String::new(),
        });
        (a.tx, a.rx) = (tx, rx);
        keys.iter().for_each(|k| a.key(k.clone()));
        for _ in 0..n {
            let m = a.rx.recv_timeout(Duration::from_secs(5)).expect("an answer");
            if let Msg::Sent { answer: Ok(_), .. } = &m {
                // (what follows a change is another question)
                let Msg::Sent { call, form, id, answer, .. } = m else { unreachable!() };
                if form && id == a.over_id {
                    a.over = Over::None;
                }
                assert!(answer.is_ok());
                a.say(call.done, false);
            } else {
                a.take(m);
            }
        }
        (a, t.join().unwrap())
    }

    #[test]
    fn a_change_is_sent_as_github_wants_it() {
        let (a, had) = with_server(vec![(204, "")], &[Key::Char('s')]);
        let r = had[0].to_lowercase();
        assert!(r.starts_with("put /user/starred/o/r http/1.1") && r.contains("content-length: 0") && r.contains("authorization: bearer secret"), "{r}");
        assert_eq!(a.note.unwrap().0, "starred");
    }

    #[test]
    fn a_refused_form_stays_open_with_the_reason() {
        let keys = [Key::Char('e'), Key::Char('h'), Key::Char('i'), Key::CtrlS];
        let (a, had) = with_server(vec![(422, r#"{"message":"Validation Failed","errors":[{"message":"too short"}]}"#)], &keys);
        assert!(had[0].ends_with(r#"{"title":"hi"}"#));
        let Over::Form(e) = &a.over else { panic!("closed") };
        assert!(e.wrong.contains("too short") && !e.sending && e.form.fields[0].value == "hi", "{}", e.wrong);
    }

    #[test]
    fn nothing_is_deleted_before_its_name_is_typed() {
        let mut keys = vec![Key::Char('D'), Key::Enter, Key::Char('o'), Key::Enter];
        keys.extend("/r".chars().map(Key::Char));
        keys.push(Key::Enter);
        let (_, had) = with_server(vec![(204, "")], &keys);
        assert!(had[0].starts_with("DELETE /repos/o/r "));
    }

    #[test]
    fn typed_words_offer_known_repositories_first() {
        let mut a = app();
        a.known = vec!["me/underlay".into(), "x/other".into()];
        a.key(Key::Char('/'));
        "underlay".chars().for_each(|c| a.key(Key::Char(c)));
        a.key(Key::Enter);
        assert_eq!(a.page().unwrap().route, "/me/underlay");
        a.key(Key::Char('/'));
        "#3".chars().for_each(|c| a.key(Key::Char(c)));
        a.key(Key::Enter);
        assert_eq!(a.page().unwrap().route, "/me/underlay/issues/3");
    }

    #[test]
    fn names_from_the_net_stay_in_the_folder() {
        let d = std::env::temp_dir();
        assert_eq!(free_name(&d, "no-such-file-x.tar.gz"), d.join("no-such-file-x.tar.gz"));
        let mut row = vec![t("abcdef")];
        paste(&mut row, 2, vec![b("XY")]);
        assert_eq!(row.iter().map(|s| s.text.as_str()).collect::<String>(), "abXYef");
        assert!(!ansi(&[t("a\x1b[2Jb")], Ground::Own([0; 3]), true).contains("\x1b[2J"));
    }
}
