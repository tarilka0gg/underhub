//! A page: blocks of text, rows and pictures, some of them things to pick
//! with their own actions; and its lines at a window's width.

use crate::text::{Cols as _, fit};
use serde_json::Value;
use std::sync::Arc;

pub type Rgb = [u8; 3];
// GitHub's dark theme
pub const GREEN: Rgb = [63, 185, 80];
pub const RED: Rgb = [248, 81, 73];
pub const PURPLE: Rgb = [171, 125, 248];
pub const BLUE: Rgb = [68, 147, 248];
pub const YELLOW: Rgb = [210, 153, 34];
pub const GREY: Rgb = [145, 152, 161];
pub const FAINT: Rgb = [61, 68, 77];
pub const ORANGE: Rgb = [240, 136, 62];
pub const WHITE: Rgb = [240, 246, 252];
/// The page, the bar over it, a box's head, a button, the count beside a name.
pub const PAGE: Rgb = [13, 17, 23];
pub const BAR: Rgb = [1, 4, 9];
pub const HEAD: Rgb = [21, 27, 35];
pub const BUTTON: Rgb = [33, 40, 48];
pub const COUNT: Rgb = [47, 54, 66];
/// The row one is on.
pub const CHOSEN: Rgb = [27, 34, 44];
/// The line under the tab one is on.
pub const HERE: Rgb = [247, 129, 102];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub fg: Option<Rgb>,
    pub bg: Option<Rgb>,
    pub bold: bool,
    pub italic: bool,
    pub under: bool,
    pub strike: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub look: Look,
    pub link: Option<Arc<str>>,
}

/// Plain words.
pub fn t(s: impl Into<String>) -> Span {
    Span { text: s.into(), ..Span::default() }
}
pub fn c(s: impl Into<String>, fg: Rgb) -> Span {
    Span { text: s.into(), look: Look { fg: Some(fg), ..Look::default() }, link: None }
}
pub fn b(s: impl Into<String>) -> Span {
    Span { text: s.into(), look: Look { bold: true, ..Look::default() }, link: None }
}
pub fn grey(s: impl Into<String>) -> Span {
    c(s, GREY)
}
impl Span {
    pub fn bold(mut self) -> Span {
        self.look.bold = true;
        self
    }
    pub fn to(mut self, link: impl Into<String>) -> Span {
        self.link = Some(Arc::from(link.into()));
        self
    }
    pub fn on(mut self, bg: Rgb) -> Span {
        self.look.bg = Some(bg);
        self
    }
}

/// An icon and a space.
pub fn ic(i: char, fg: Rgb) -> Span {
    c(format!("{i} "), fg)
}

/// Something small that says what a thing is: Public, Latest, Member.
pub fn pill(s: &str, fg: Rgb) -> Span {
    c(format!(" {s} "), fg).on(if fg == GREY { BUTTON } else { dim(fg) })
}
/// A colour as a ground for words of the same colour.
pub fn dim(c: Rgb) -> Rgb {
    [0, 1, 2].map(|i| ((u16::from(c[i]) * 22 + u16::from(PAGE[i]) * 78) / 100) as u8)
}
/// How many, as beside a tab's name.
pub fn count(n: &str) -> Span {
    if n.is_empty() { t("") } else { c(format!(" {n} "), WHITE).on(COUNT) }
}
/// A thing to press: `to` is an address, `act:x` for the page's action x, or
/// nothing for what Enter does on its line.
pub fn button(words: impl Into<String>, to: impl Into<String>) -> Span {
    c(format!(" {} ", words.into()), WHITE).on(BUTTON).to(own(to.into()))
}
fn own(to: String) -> String {
    if to.is_empty() { "own:".into() } else { to }
}
pub fn green(words: impl Into<String>, to: impl Into<String>) -> Span {
    c(format!(" {} ", words.into()), [255, 255, 255]).on([35, 134, 54]).bold().to(own(to.into()))
}
/// A face two columns wide in a line of text, and where it leads.
pub fn mug(src: &str, to: impl std::fmt::Display) -> Span {
    t("  ").to(format!("face:{src}|{to}"))
}
/// A link as (picture, address).
/// A picture in a line of text; how large it is, is known once it is here.
pub fn pic(src: &str, alt: &str, want: Want, to: &str) -> Span {
    let n = |v: Option<u32>| v.map_or(String::new(), |v| v.to_string());
    let link = format!("pic:{},{},{}:{}|{to}", n(want.width), n(want.height), n(want.percent), src.replace('|', "%7C"));
    Span { text: format!("[{}]", if alt.is_empty() { "picture" } else { alt }), look: Look { fg: Some(GREY), ..Look::default() }, link: Some(link.into()) }
}
/// A link of `pic` as (size, picture, address).
pub fn split_pic(link: &str) -> Option<(Want, &str, &str)> {
    let (size, rest) = link.strip_prefix("pic:")?.split_once(':')?;
    let (src, to) = rest.split_once('|')?;
    let mut n = size.split(',').map(|n| n.parse().ok());
    Some((Want { width: n.next()?, height: n.next()?, percent: n.next()? }, src, to))
}
pub fn split_face(link: &str) -> (Option<&str>, &str) {
    link.strip_prefix("face:").and_then(|l| l.split_once('|')).map_or((None, link), |(f, to)| (Some(f), to))
}
/// A title with `code` in it.
pub fn title(s: &str, to: &str) -> Vec<Span> {
    let bits: Vec<&str> = s.split('`').collect();
    let even = bits.len() % 2 == 1;
    let mut out = Vec::new();
    for (i, x) in bits.iter().enumerate().filter(|x| !x.1.is_empty()) {
        let mut p = b(if even { (*x).to_string() } else { s.to_string() });
        if even && i % 2 == 1 {
            p = p.on(BUTTON);
        }
        out.push(if to.is_empty() { p } else { p.to(to) });
        if !even {
            break;
        }
    }
    out
}

/// `#1f6feb` or `1f6feb`.
pub fn hex(s: &str) -> Rgb {
    let n = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0x8b_94_9e);
    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
}

/// A label's text on its colour, as the web draws it.
pub fn label(name: &str, color: &str) -> Span {
    let bg = hex(color);
    let light = u32::from(bg[0]) * 299 + u32::from(bg[1]) * 587 + u32::from(bg[2]) * 114 > 140_000;
    let mut s = c(format!(" {name} "), if light { [20, 20, 20] } else { [255, 255, 255] }).on(bg);
    s.look.bold = false;
    s
}

#[derive(Clone, Debug)]
pub enum Block {
    /// Wrapped at words; `hang` columns before every line but the first, `bar` a quote's line.
    Text {
        spans: Vec<Span>,
        indent: u16,
        hang: u16,
        bars: u16,
        mid: bool,
    },
    /// One line, cut; `right` at the window's edge.
    Row {
        left: Vec<Span>,
        right: Vec<Span>,
        indent: u16,
    },
    /// One line as it is (code), moved sideways instead of wrapped.
    Raw {
        gutter: Vec<Span>,
        spans: Vec<Span>,
        bg: Option<Rgb>,
        indent: u16,
    },
    /// A picture on its own.
    Pic {
        src: String,
        alt: String,
        link: Option<Arc<str>>,
        indent: u16,
        want: Want,
    },
    /// A picture at the edge, with what follows beside it.
    Float {
        pic: Span,
        right: bool,
    },
    /// A table: its cells hold anything.
    Grid {
        rows: Vec<Vec<Cell>>,
        head: bool,
        indent: u16,
    },
    /// A small picture (a face) with blocks beside it.
    Side {
        src: String,
        cols: u16,
        rows: u16,
        body: Vec<Block>,
    },
    /// `a` has `share` percent of the line, `b` what is left, `right` its edge.
    Cells {
        a: Vec<Span>,
        b: Vec<Span>,
        right: Vec<Span>,
        share: u16,
    },
    /// Drawn as wide as there is room.
    Chart {
        chart: Arc<crate::chart::Chart>,
        rows: u16,
    },
    /// Boxes beside each other, as many as there is room for.
    Cards(Vec<Vec<(Block, Option<usize>)>>),
    /// Two things beside each other; the second is another item.
    Pair {
        left: Vec<Block>,
        right: Vec<Block>,
        item: Option<usize>,
    },
    /// A border begins; with `head` its first lines, up to the `Split`, are its title.
    Open {
        head: bool,
        color: Rgb,
    },
    Split,
    Close,
    /// A line across, the part under the tab one is on in its colour.
    Under {
        from: u16,
        len: u16,
    },
    Gap,
    Rule,
}

/// How large a picture shall be, in pixels or in percent of the room.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Want {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub percent: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Align {
    #[default]
    Left,
    Middle,
    Right,
}

#[derive(Clone, Debug, Default)]
pub struct Cell {
    pub blocks: Vec<(Block, Option<usize>)>,
    pub align: Align,
    /// Of the table's width.
    pub percent: Option<u32>,
}

/// Every picture of a block.
pub fn pictures(b: &Block, f: &mut dyn FnMut(&str)) {
    let mut span = |s: &Span| {
        if let Some((_, src, _)) = s.link.as_deref().and_then(split_pic) {
            f(src);
        }
    };
    match b {
        Block::Text { spans, .. } => spans.iter().for_each(span),
        Block::Float { pic, .. } => span(pic),
        Block::Pic { src, .. } | Block::Side { src, .. } => f(src),
        Block::Grid { rows, .. } => rows.iter().flatten().flat_map(|c| &c.blocks).for_each(|b| pictures(&b.0, f)),
        _ => {}
    }
}

/// A line of the menu beside a page.
#[derive(Clone, Debug, Default)]
pub struct Nav {
    pub icon: Option<(char, Rgb)>,
    pub name: String,
    pub to: String,
    pub count: String,
    pub here: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Item {
    /// Where Enter goes.
    pub go: Option<String>,
    pub acts: Vec<Act>,
    /// `#anchor` of an address.
    pub anchor: String,
    /// `}` and `{` jump between these (files of a diff, comments).
    pub mark: bool,
    /// Said for `y` when it is no address (a line of a log).
    pub words: String,
}

#[derive(Clone, Debug)]
pub struct Act {
    pub key: char,
    pub label: String,
    pub what: Do,
}

#[derive(Clone, Debug)]
pub enum Do {
    Go(String),
    Call(Call),
    Form(Form),
    Copy(String),
    Browser(String),
    /// One of a list of GitHub's, found by typing; `{}` of `to` becomes it.
    Choose {
        title: String,
        path: String,
        value: &'static str,
        words: &'static str,
        to: String,
    },
    Menu(Vec<Act>),
    /// Save what an address of the API gives as a file.
    Download {
        path: String,
        name: String,
    },
    /// A program in this terminal, in a folder asked for first.
    Clone {
        url: String,
        name: String,
    },
    /// `git fetch` and switch to a pull request in the clone the user names.
    Checkout {
        repo: String,
        number: i64,
    },
    Upload {
        path: String,
        repo_file: bool,
        branch: String,
    },
}

/// What happens after a change went well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Then {
    Refresh,
    Back,
    Go(String),
    /// Go to the address in this field of the answer.
    GoTo(&'static str),
}

/// One change to send.
#[derive(Clone, Debug)]
pub struct Call {
    pub method: &'static str,
    pub path: String,
    pub body: Value,
    /// Asked before; the words the user must type for what cannot be undone.
    pub ask: Option<String>,
    pub type_in: Option<String>,
    pub done: String,
    pub then: Then,
    /// Sent after it, one by one.
    pub more: Vec<Call>,
}

pub fn call(method: &'static str, path: impl Into<String>, body: Value, done: impl Into<String>) -> Call {
    Call { method, path: path.into(), body, ask: None, type_in: None, done: done.into(), then: Then::Refresh, more: vec![] }
}
/// A GraphQL mutation; `fields` is what it returns.
pub fn mutate(name: &str, kind: &str, input: Value, done: impl Into<String>) -> Call {
    call(
        "POST",
        "graphql",
        serde_json::json!({ "query": format!("mutation($i:{kind}!){{{name}(input:$i){{clientMutationId}}}}"), "variables": { "i": input } }),
        done,
    )
}
impl Call {
    pub fn ask(mut self, q: impl Into<String>) -> Call {
        self.ask = Some(q.into());
        self
    }
    pub fn type_in(mut self, w: impl Into<String>) -> Call {
        self.type_in = Some(w.into());
        self
    }
    pub fn then(mut self, t: Then) -> Call {
        self.then = t;
        self
    }
    pub fn also(mut self, c: Call) -> Call {
        self.more.push(c);
        self
    }
}

#[derive(Clone, Debug)]
pub enum Kind {
    Line,
    /// Many lines; Ctrl-E opens the editor.
    Long,
    Num,
    Bool,
    /// One of these: (value, words).
    Pick(Vec<(String, String)>),
    /// Any of these.
    Many(Vec<(String, String)>),
    /// `Pick` or `Many` of what an address of the API lists.
    From {
        path: String,
        value: &'static str,
        words: &'static str,
        many: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Field {
    /// Where the value goes in the body (a JSON pointer), or `{name}` in the address.
    pub at: String,
    pub label: String,
    pub kind: Kind,
    /// Text, `true`, or a list as lines.
    pub value: String,
    pub must: bool,
    /// Sent even when empty (to clear it).
    pub clear: bool,
    /// Sent as base64 (a file's content).
    pub b64: bool,
}

pub fn field(at: impl Into<String>, label: impl Into<String>, kind: Kind) -> Field {
    Field { at: at.into(), label: label.into(), kind, value: String::new(), must: false, clear: false, b64: false }
}
impl Field {
    pub fn is(mut self, v: impl Into<String>) -> Field {
        self.value = v.into();
        self.clear = true;
        self
    }
    pub fn must(mut self) -> Field {
        self.must = true;
        self
    }
    pub fn b64(mut self) -> Field {
        self.b64 = true;
        self
    }
}
pub fn pick(o: &[(&str, &str)]) -> Kind {
    Kind::Pick(o.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect())
}

#[derive(Clone, Debug)]
pub struct Form {
    pub title: String,
    pub fields: Vec<Field>,
    pub call: Call,
    /// The editor opens at once for this field.
    pub edit: Option<usize>,
    /// A search: the form only makes the address `call.path` to go to.
    pub goes: bool,
}

pub fn form(title: impl Into<String>, fields: Vec<Field>, call: Call) -> Do {
    Do::Form(Form { title: title.into(), fields, call, edit: None, goes: false })
}

pub fn act(key: char, label: impl Into<String>, what: Do) -> Act {
    let mut label = label.into();
    // (names of people, branches and the like have no key: they stay as they are)
    if let (true, Some(ch)) = (key != ' ', label.chars().next().filter(char::is_ascii_lowercase)) {
        label.replace_range(..1, &ch.to_ascii_uppercase().to_string());
    }
    Act { key, label, what }
}

#[derive(Clone, Debug, Default)]
pub struct Doc {
    pub title: String,
    pub blocks: Vec<(Block, Option<usize>)>,
    pub items: Vec<Item>,
    pub acts: Vec<Act>,
    /// Name, address, number (issues open…); the page's own is `tab`.
    pub tabs: Vec<(String, String, String)>,
    pub tab: usize,
    /// The next page of the list.
    pub next: Option<String>,
    /// Load again after so many seconds (a run in progress).
    pub again: Option<u64>,
    /// Actions given to every item made now.
    pub around: Vec<Act>,
    /// What stands beside the page: on the left it stays while the page moves.
    pub side: Vec<(Block, Option<usize>)>,
    pub side_left: bool,
    /// In a narrow window it comes before the page, not after it.
    pub side_first: bool,
    /// The menu beside the page (made into `side` when all is there).
    pub nav: Vec<Nav>,
    /// Not shown over the page in a narrow window.
    pub nav_quiet: bool,
    /// What is put now goes beside the page.
    pub aside: bool,
    /// Items before the list that may be empty.
    pub before: usize,
    /// How many boxes are open.
    pub boxes: usize,
}

impl Doc {
    pub fn new(title: impl Into<String>) -> Doc {
        Doc { title: title.into(), ..Doc::default() }
    }

    pub fn out(&mut self) -> &mut Vec<(Block, Option<usize>)> {
        if self.aside { &mut self.side } else { &mut self.blocks }
    }

    pub fn put(&mut self, b: Block) {
        let last = self.items.len().checked_sub(1);
        let item = matches!(b, Block::Gap | Block::Rule).then_some(None).unwrap_or(last);
        self.out().push((b, item));
    }

    /// A block that belongs to nothing that can be picked.
    pub fn free(&mut self, b: Block) {
        self.out().push((b, None));
    }

    /// A line that cannot be picked; its links and buttons can be pressed.
    pub fn line(&mut self, left: Vec<Span>, right: Vec<Span>) {
        self.free(Block::Row { left, right, indent: 0 });
    }

    /// A box with a title line; `split` or `rows` follow.
    pub fn open(&mut self, left: Vec<Span>, right: Vec<Span>) {
        self.free(Block::Open { head: true, color: FAINT });
        self.boxes += 1;
        self.line(left, right);
        self.free(Block::Split);
        self.before = self.items.len();
    }
    pub fn close(&mut self) {
        self.boxes = self.boxes.saturating_sub(1);
        self.free(Block::Close);
    }
    /// A line between two rows of a box, but not before the first.
    pub fn split(&mut self) {
        if !matches!(self.out().last(), None | Some((Block::Open { .. } | Block::Split, _))) {
            self.free(Block::Split);
        }
    }
    /// A list that goes on: its next page has no title.
    pub fn list(&mut self, first: bool, left: Vec<Span>, right: Vec<Span>) {
        if first {
            self.open(left, right);
        } else {
            self.free(Block::Open { head: false, color: FAINT });
            self.boxes += 1;
            self.before = self.items.len();
        }
    }
    /// A box without a title.
    pub fn plain_box(&mut self) {
        self.list(false, vec![], vec![]);
    }
    /// A line before the next thing of a list.
    pub fn between(&mut self) {
        if self.boxes > 0 {
            return self.split();
        }
        if !matches!(self.out().last(), None | Some((Block::Gap | Block::Rule | Block::Under { .. }, _))) {
            self.free(Block::Rule);
        }
    }

    /// The page's name in large (as large as a terminal has it), its buttons.
    pub fn name(&mut self, s: impl Into<String>, buttons: Vec<Span>) {
        self.line(vec![b(s)], buttons);
        self.free(Block::Gap);
    }

    /// Tabs within a page: (name, how many, address, whether it is this one).
    pub fn under(&mut self, tabs: &[(String, String, String, bool)], right: Vec<Span>) {
        let (mut left, mut from, mut len) = (Vec::new(), 0, 0);
        for (name, n, to, here) in tabs {
            let one = [c(format!(" {name} "), WHITE).to(to.clone()), count(n), t(" ")];
            if *here {
                (from, len) = (width(&left), width(&one));
            }
            left.extend(one);
        }
        let go = tabs.iter().map(|x| act(' ', x.0.trim(), Do::Go(x.2.clone()))).collect();
        self.item(Item { acts: vec![act('\n', "Tabs", Do::Menu(go))], ..Item::default() });
        self.put(Block::Row { left, right, indent: 0 });
        self.free(Block::Under { from: from as u16, len: len as u16 });
    }

    /// What was put since `from` gets a name, the button of the action `n`, and
    /// a box with a line between its things.
    pub fn section(&mut self, from: usize, name: &str) {
        let tail = self.blocks.split_off(from);
        let new = self.acts.iter().find(|a| a.key == 'n').map(|a| green(a.label.clone(), "act:n"));
        self.name(name, new.into_iter().collect());
        self.plain_box();
        let mut last = None;
        for (b, i) in tail.into_iter().filter(|(b, _)| !matches!(b, Block::Rule)) {
            if i.is_some() && i != last {
                self.split();
                last = i;
            }
            self.blocks.push((b, i));
        }
        if matches!(self.blocks.last(), Some((Block::Open { .. }, _))) {
            self.say(vec![grey("There is nothing here yet.")]);
        }
        self.close();
    }

    /// A heading of what stands beside the page.
    pub fn part(&mut self, s: &str, right: Vec<Span>) {
        if !self.out().is_empty() {
            self.free(Block::Rule);
        }
        self.line(vec![b(s)], right);
    }

    pub fn nav(&mut self, icon: char, name: impl Into<String>, to: impl Into<String>, here: bool) {
        self.nav.push(Nav { icon: Some((icon, GREY)), name: name.into(), to: to.into(), count: String::new(), here });
    }
    /// A heading in that menu.
    pub fn nav_head(&mut self, name: &str) {
        self.nav.push(Nav { name: name.into(), ..Nav::default() });
    }

    /// Make the menu's lines things to pick.
    pub fn finish(&mut self) {
        self.around.clear();
        self.aside = false;
        if self.nav.is_empty() || !self.side.is_empty() {
            return;
        }
        self.side_left = true;
        self.aside = true;
        for n in self.nav.clone() {
            if n.to.is_empty() {
                self.gap();
                self.line(vec![grey(n.name).bold()], vec![]);
                continue;
            }
            let mut left = vec![c(if n.here { "▌" } else { " " }, BLUE)];
            left.extend(n.icon.map(|(i, fg)| ic(i, fg)));
            left.push(if n.here { b(n.name) } else { t(n.name) });
            self.row(n.to, left, vec![grey(n.count)]);
        }
        self.aside = false;
    }

    pub fn item(&mut self, i: Item) -> &mut Item {
        let mut i = i;
        i.acts.extend(self.around.iter().cloned());
        self.items.push(i);
        self.items.last_mut().expect("just added")
    }

    /// A line of a list that goes somewhere.
    pub fn row(&mut self, go: impl Into<String>, left: Vec<Span>, right: Vec<Span>) {
        let go = go.into();
        self.item(Item { go: (!go.is_empty()).then_some(go), ..Item::default() });
        self.put(Block::Row { left, right, indent: 0 });
    }

    /// The second line of the last row.
    pub fn sub(&mut self, left: Vec<Span>) {
        self.put(Block::Row { left, right: vec![], indent: 2 });
    }

    pub fn say(&mut self, spans: Vec<Span>) {
        self.free(Block::Text { spans, indent: 0, hang: 0, bars: 0, mid: false });
    }

    pub fn gap(&mut self) {
        self.free(Block::Gap);
    }

    /// Something to pick that only has actions.
    pub fn with(&mut self, acts: Vec<Act>, left: Vec<Span>, right: Vec<Span>) {
        self.item(Item { acts, ..Item::default() });
        self.put(Block::Row { left, right, indent: 0 });
    }

    pub fn act(&mut self, key: char, label: impl Into<String>, what: Do) {
        self.acts.push(act(key, label, what));
    }

    /// The last item's actions go before those already around it.
    pub fn act_here(&mut self, key: char, label: impl Into<String>, what: Do) {
        if let Some(i) = self.items.last_mut() {
            i.acts.push(act(key, label, what));
        }
    }

    pub fn tab(&mut self, name: &str, to: impl Into<String>, count: impl Into<String>, here: bool) {
        if here {
            self.tab = self.tabs.len();
        }
        self.tabs.push((name.into(), to.into(), count.into()));
    }

    /// The next page's blocks after this one's.
    pub fn append(&mut self, more: Doc) {
        let n = self.items.len();
        self.items.extend(more.items);
        let mut blocks = more.blocks;
        // the box at the end goes on
        if matches!(self.blocks.last(), Some((Block::Close, _))) && matches!(blocks.first(), Some((Block::Open { head: false, .. }, _))) {
            self.blocks.pop();
            blocks[0].0 = Block::Split;
        }
        self.blocks.extend(blocks.into_iter().map(|(mut b, i)| {
            if let Block::Pair { item: Some(i), .. } = &mut b {
                *i += n;
            }
            (b, i.map(|i| i + n))
        }));
        self.next = more.next;
    }
}

/// A picture on a line: which, its size in cells, and how far down it this line is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub src: String,
    pub col: u16,
    pub cols: u16,
    pub rows: u16,
    pub row: u16,
}

#[derive(Clone, Debug, Default)]
pub struct Line {
    pub spans: Vec<Span>,
    pub item: Option<usize>,
    /// Other items from these columns on.
    pub also: Vec<(u16, Option<usize>)>,
    pub pics: Vec<Shown>,
}

impl Line {
    pub fn has(&self, i: usize) -> bool {
        self.item == Some(i) || self.also.iter().any(|a| a.1 == Some(i))
    }

    pub fn item_at(&self, x: u16) -> Option<usize> {
        self.also.iter().rev().find(|a| a.0 <= x).map_or(self.item, |a| a.1)
    }

    /// Moved to the right, behind `n` empty columns.
    fn moved(&mut self, n: u16) {
        if n > 0 {
            self.spans.insert(0, t(" ".repeat(usize::from(n))));
            self.shift(n);
        }
    }

    fn shift(&mut self, n: u16) {
        self.pics.iter_mut().for_each(|p| p.col += n);
        self.also.iter_mut().for_each(|a| a.0 += n);
    }
}

/// How pictures and code are laid out.
pub struct Space<'a> {
    pub width: u16,
    /// Rows the largest picture may take.
    pub height: u16,
    pub cell: (u16, u16),
    pub shift: usize,
    pub fold: bool,
    /// A picture's size, once it is here; None when it cannot be shown.
    pub size: &'a dyn Fn(&str) -> Option<(u32, u32)>,
}

pub fn width(s: &[Span]) -> usize {
    s.iter().map(|s| s.text.width()).sum()
}

/// Cut to `w` columns.
pub fn cut(spans: &[Span], w: usize) -> Vec<Span> {
    let mut left = w;
    let mut out = Vec::new();
    let total = width(spans);
    for s in spans {
        let n = s.text.width();
        if n <= left && (total <= w || n < left) {
            left -= n;
            out.push(s.clone());
            continue;
        }
        if left > 0 {
            // (its last column is the … that says more follows)
            let text = if n < left { s.text.clone() } else { fit(&format!("{}  ", s.text), left) };
            out.push(Span { text, ..s.clone() });
        }
        break;
    }
    out
}

/// `spans` without their first `n` columns.
fn skip(spans: &[Span], n: usize) -> Vec<Span> {
    let mut n = n;
    let mut out = Vec::new();
    for s in spans {
        let w = s.text.width();
        if n >= w {
            n -= w;
            continue;
        }
        let mut text = s.text.as_str();
        while n > 0 {
            let Some(ch) = text.chars().next() else { break };
            n = n.saturating_sub(ch.to_string().width());
            text = &text[ch.len_utf8()..];
        }
        out.push(Span { text: text.to_string(), ..s.clone() });
    }
    out
}

/// Lines of at most `w` columns, broken at spaces; `hang` is taken off all but the first.
pub fn wrap(spans: &[Span], w: usize, hang: usize) -> Vec<Vec<Span>> {
    let w = w.max(4);
    let mut lines: Vec<Vec<Span>> = vec![vec![]];
    let mut used = 0;
    // words may run through several spans ("**bold**,"): glued until a space
    let mut word: Vec<Span> = Vec::new();
    let mut word_w = 0;
    let mut space: Option<Span> = None;
    fn push(line: &mut Vec<Span>, s: Span) {
        match line.last_mut() {
            Some(l) if l.look == s.look && l.link == s.link => l.text.push_str(&s.text),
            _ => line.push(s),
        }
    }
    let flush = |lines: &mut Vec<Vec<Span>>, used: &mut usize, word: &mut Vec<Span>, word_w: &mut usize, space: &mut Option<Span>| {
        if word.is_empty() {
            return;
        }
        let room = |lines: &Vec<Vec<Span>>| if lines.len() > 1 { w.saturating_sub(hang).max(4) } else { w };
        let gap = space.as_ref().map_or(0, |s| s.text.width());
        if *used > 0 && *used + gap + *word_w > room(lines) {
            lines.push(vec![]);
            *used = 0;
        } else if let Some(s) = space.take().filter(|_| *used > 0 || lines.len() == 1) {
            *used += gap;
            push(lines.last_mut().expect("never empty"), s);
        }
        *space = None;
        for s in word.drain(..) {
            let n = s.text.width();
            if *used + n <= room(lines) {
                *used += n;
                push(lines.last_mut().expect("never empty"), s);
                continue;
            }
            // longer than a line: goes on in the next
            for ch in s.text.chars() {
                let n = ch.to_string().width();
                if *used + n > room(lines) {
                    lines.push(vec![]);
                    *used = 0;
                }
                *used += n;
                push(lines.last_mut().expect("never empty"), Span { text: ch.to_string(), look: s.look, link: s.link.clone() });
            }
        }
        *word_w = 0;
    };
    for s in spans {
        // a label is one word
        let whole = s.look.bg.is_some() && s.text.starts_with(' ');
        let mut rest = s.text.as_str();
        while !rest.is_empty() {
            if let Some(r) = rest.strip_prefix('\n') {
                flush(&mut lines, &mut used, &mut word, &mut word_w, &mut space);
                lines.push(vec![]);
                (used, space, rest) = (0, None, r);
                continue;
            }
            let end = if whole { rest.len() } else { rest.find([' ', '\n']).unwrap_or(rest.len()) };
            if end == 0 {
                flush(&mut lines, &mut used, &mut word, &mut word_w, &mut space);
                let n = rest.len() - rest.trim_start_matches(' ').len();
                space = Some(Span { text: rest[..n].to_string(), ..s.clone() });
                rest = &rest[n..];
                continue;
            }
            let part = Span { text: rest[..end].to_string(), ..s.clone() };
            word_w += part.text.width();
            word.push(part);
            rest = &rest[end..];
        }
    }
    flush(&mut lines, &mut used, &mut word, &mut word_w, &mut space);
    lines
}

/// The size a picture shall have.
fn pixels(size: (u32, u32), want: Want, cols: u16, cell: (u16, u16)) -> (f64, f64) {
    let (w, h) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let some = |v: Option<u32>| v.filter(|v| *v > 0).map(f64::from);
    let wide = some(want.width).or_else(|| Some(some(want.percent)? / 100.0 * f64::from(cols) * f64::from(cell.0)));
    match (wide, some(want.height)) {
        (Some(x), Some(y)) => (x, y),
        (Some(x), None) => (x, h * x / w),
        (None, Some(y)) => (w * y / h, y),
        (None, None) => (w, h),
    }
}

/// A picture's place: its own size at most, no wider or higher than there is room.
pub fn place(size: (u32, u32), want: Want, cols: u16, rows: u16, cell: (u16, u16)) -> (u16, u16) {
    let (w, h) = pixels(size, want, cols, cell);
    let k = (f64::from(cols) * f64::from(cell.0) / w).min(f64::from(rows) * f64::from(cell.1) / h).min(1.0);
    let n = |v: f64, c: u16, max: u16| ((v * k / f64::from(c)).ceil() as u16).clamp(1, max.max(1));
    (n(w, cell.0, cols), n(h, cell.1, rows))
}

pub fn layout(blocks: &[(Block, Option<usize>)], sp: &Space) -> Vec<Line> {
    let mut out = Vec::new();
    // the boxes one is in: their colour, and whether this is their title
    let mut boxes: Vec<(Rgb, bool)> = Vec::new();
    let mut float: Option<Floating> = None;
    let w = |n: usize| sp.width.saturating_sub(4 * n as u16).max(8);
    for (b, item) in blocks {
        if matches!(b, Block::Open { .. } | Block::Split | Block::Close | Block::Float { .. } | Block::Grid { .. }) {
            finish_float(&mut float, &mut out, &boxes, &w);
        }
        let from = out.len();
        let edge =
            |n: usize, l: &str, r: &str, fg: Rgb| Line { spans: vec![c(format!("{l}{}{r}", "─".repeat(usize::from(w(n)) - 2)), fg)], ..Line::default() };
        let mut around = boxes.len();
        match b {
            Block::Open { head, color } => {
                out.push(edge(boxes.len(), "╭", "╮", *color));
                boxes.push((*color, *head));
            }
            Block::Split | Block::Close if boxes.is_empty() => continue,
            Block::Split => {
                around -= 1;
                let (color, head) = &mut boxes[around];
                *head = false;
                out.push(edge(around, "├", "┤", *color));
            }
            Block::Close => {
                around -= 1;
                let (color, _) = boxes.pop().expect("looked at");
                out.push(edge(around, "╰", "╯", color));
            }
            Block::Float { pic, right } => {
                let all = w(boxes.len());
                let known = pic.link.as_deref().and_then(split_pic).and_then(|(want, src, to)| Some(((sp.size)(src)?, want, src, to)));
                match known {
                    Some((size, want, src, to)) if all >= 40 => {
                        let (cols, rows) = place(size, want, all / 2, sp.height, sp.cell);
                        let pic = Shown { src: src.into(), col: 0, cols, rows, row: 0 };
                        float = Some(Floating { pic, link: (!to.is_empty()).then(|| to.into()), right: *right, deep: boxes.len() });
                    }
                    _ => words(std::slice::from_ref(pic), sp, all, (0, 0, 0, false), &mut out),
                }
            }
            b => match &mut float {
                Some(f) => {
                    let all = w(boxes.len());
                    lay(b, sp, f.room(all), &mut out);
                    out[from..].iter_mut().for_each(|l| {
                        if f.pic.row < f.pic.rows {
                            f.beside(l, all);
                        }
                    });
                    if f.pic.row >= f.pic.rows {
                        float = None;
                    }
                }
                None => lay(b, sp, w(boxes.len()), &mut out),
            },
        }
        for l in &mut out[from..] {
            if l.item.is_none() {
                l.item = *item;
            }
            l.also.iter_mut().for_each(|a| a.1 = a.1.or(*item));
        }
        fence(&mut out[from..], &boxes[..around.min(boxes.len())], &w);
    }
    finish_float(&mut float, &mut out, &boxes, &w);
    out
}

/// The sides of the boxes around these lines.
fn fence(lines: &mut [Line], boxes: &[(Rgb, bool)], w: &dyn Fn(usize) -> u16) {
    for l in lines {
        for (n, (color, head)) in boxes.iter().enumerate().rev() {
            let room = usize::from(w(n + 1));
            let have = width(&l.spans);
            l.spans.insert(0, t(" "));
            l.spans.push(t(" ".repeat(room.saturating_sub(have) + 1)));
            if *head {
                l.spans.iter_mut().for_each(|s| s.look.bg = s.look.bg.or(Some(HEAD)));
            }
            l.spans.insert(0, c("│", *color));
            l.spans.push(c("│", *color));
            l.shift(2);
        }
    }
}

/// A picture at the edge, beside the lines being laid.
struct Floating {
    pic: Shown,
    link: Option<Arc<str>>,
    right: bool,
    /// How many boxes it is in.
    deep: usize,
}

impl Floating {
    fn room(&self, w: u16) -> u16 {
        w.saturating_sub(self.pic.cols + 2)
    }

    /// Its next row, beside this line; `w` is the room of both.
    fn beside(&mut self, l: &mut Line, w: u16) {
        let blank = Span { text: "\u{a0}".repeat(usize::from(self.pic.cols)), link: self.link.clone(), ..Span::default() };
        let mut p = self.pic.clone();
        if self.right {
            let have = width(&l.spans);
            p.col = w - p.cols;
            l.spans.extend([t(" ".repeat(usize::from(p.col).saturating_sub(have))), blank]);
        } else {
            l.moved(p.cols + 2);
            l.spans[0].text.truncate(2);
            l.spans.insert(0, blank);
        }
        l.pics.push(p);
        self.pic.row += 1;
    }
}

/// The rows that are left when nothing more comes beside it.
fn finish_float(float: &mut Option<Floating>, out: &mut Vec<Line>, boxes: &[(Rgb, bool)], w: &dyn Fn(usize) -> u16) {
    let Some(mut f) = float.take() else { return };
    let from = out.len();
    while f.pic.row < f.pic.rows {
        let mut l = Line::default();
        f.beside(&mut l, w(f.deep));
        out.push(l);
    }
    fence(&mut out[from..], &boxes[..f.deep.min(boxes.len())], w);
}

fn lay(b: &Block, sp: &Space, width_: u16, out: &mut Vec<Line>) {
    let w = usize::from(width_);
    let line = |spans: Vec<Span>| Line { spans, ..Line::default() };
    let pad = |n: u16| t(" ".repeat(usize::from(n)));
    match b {
        Block::Gap => out.push(Line::default()),
        Block::Rule => out.push(line(vec![c("─".repeat(w), FAINT)])),
        Block::Under { from, len } => {
            let from = usize::from(*from).min(w);
            let len = usize::from(*len).min(w - from);
            out.push(line(vec![c("─".repeat(from), FAINT), c("━".repeat(len), HERE), c("─".repeat(w - from - len), FAINT)]));
        }
        // (these are `layout`'s)
        Block::Open { .. } | Block::Split | Block::Close | Block::Float { .. } => {}
        Block::Grid { rows, head, indent } => {
            let from = out.len();
            grid(rows, *head, sp, width_.saturating_sub(*indent), out);
            out[from..].iter_mut().for_each(|l| l.moved(*indent));
        }
        Block::Cells { a, b, right, share } => {
            let r = width(right).min(w / 3);
            let room = w.saturating_sub(r + 2);
            let first = if w < 70 { room } else { (w * usize::from(*share) / 100).min(room) };
            let a = cut(a, first.saturating_sub(2));
            let b = if w < 70 { vec![] } else { cut(b, room - first) };
            let (na, nb) = (width(&a), width(&b));
            let mut all = a;
            all.push(t(" ".repeat(first - na)));
            all.extend(b);
            all.push(t(" ".repeat(w - first - nb - r)));
            all.extend(cut(right, r));
            out.push(line(all));
        }
        Block::Chart { chart, .. } if sp.cell.0 == 0 => out.push(line(vec![c(chart.words(), BLUE)])),
        Block::Chart { chart, rows } => {
            let svg = chart.svg(u32::from(width_) * u32::from(sp.cell.0), u32::from(*rows) * u32::from(sp.cell.1), sp.cell.1);
            let src = format!("svg:{svg}");
            for row in 0..*rows {
                out.push(Line {
                    spans: vec![t(" ".repeat(w))],
                    pics: vec![Shown { src: src.clone(), col: 0, cols: width_, rows: *rows, row }],
                    ..Line::default()
                });
            }
        }
        Block::Cards(cards) => {
            let n = (w / 44).clamp(1, 3);
            let one = (w - 2 * (n - 1)) / n;
            for group in cards.chunks(n) {
                let lay = |b: &[(Block, Option<usize>)]| layout(b, &Space { width: one as u16, ..*sp });
                let mut laid: Vec<Vec<Line>> = group.iter().map(|b| lay(b)).collect();
                // boxes of one height: the chart takes what is left
                let high = laid.iter().map(Vec::len).max().unwrap_or(0);
                for (l, b) in laid.iter_mut().zip(group).filter(|(l, _)| l.len() < high) {
                    let mut b = b.clone();
                    for (b, _) in &mut b {
                        if let Block::Chart { rows, .. } = b {
                            *rows += (high - l.len()) as u16;
                        }
                    }
                    *l = lay(&b);
                }
                for y in 0..laid.iter().map(Vec::len).max().unwrap_or(0) {
                    let mut all = Line::default();
                    for (i, mut l) in laid.iter().map(|l| l.get(y).cloned().unwrap_or_default()).enumerate() {
                        let x = i * (one + 2);
                        all.spans.push(t(" ".repeat(x.saturating_sub(width(&all.spans)))));
                        all.spans.append(&mut l.spans);
                        l.shift(x as u16);
                        if i == 0 {
                            all.item = l.item;
                        } else {
                            // (the gap between two is nobody's)
                            all.also.extend([(x as u16 - 2, None), (x as u16, l.item)]);
                        }
                        all.also.append(&mut l.also);
                        all.pics.append(&mut l.pics);
                    }
                    out.push(all);
                }
            }
        }
        Block::Pair { left, right, item } => {
            let half = width_.saturating_sub(2) / 2;
            let side = |b: &[Block]| {
                let b: Vec<_> = b.iter().map(|b| (b.clone(), None)).collect();
                layout(&b, &Space { width: half, ..*sp })
            };
            let (mut l, mut r) = (side(left), side(right));
            // (boxes beside each other end together)
            for (x, n) in [(l.len(), r.len()), (r.len(), l.len())].into_iter().zip(0..).map(|(v, k)| ((k, v.0), v.1)) {
                let v = if x.0 == 0 { &mut l } else { &mut r };
                if x.1 < n && x.1 > 1 {
                    let blank = c("│", FAINT);
                    let mid = Line { spans: vec![blank.clone(), t(" ".repeat(usize::from(half) - 2)), blank], ..Line::default() };
                    let at = v.len() - 1;
                    v.splice(at..at, std::iter::repeat_n(mid, n - x.1));
                }
            }
            for i in 0..l.len().max(r.len()) {
                let mut x = l.get(i).cloned().unwrap_or_default();
                x.spans.push(t(" ".repeat(usize::from(half + 2).saturating_sub(width(&x.spans)))));
                if let Some(mut y) = r.get(i).cloned() {
                    x.spans.append(&mut y.spans);
                    x.also = vec![(half + 2, *item)];
                    y.shift(half + 2);
                    x.pics.append(&mut y.pics);
                }
                out.push(x);
            }
        }
        Block::Text { spans, indent, hang, bars, mid } => words(spans, sp, width_, (*indent, *hang, *bars, *mid), out),
        Block::Row { left, right, indent } => {
            let w = w.saturating_sub(usize::from(*indent));
            let r = width(right).min(w.saturating_sub(width(left).min(w / 4) + 2));
            let room = if r > 0 { w.saturating_sub(r + 2) } else { w };
            let l = cut(left, room);
            let mut all = vec![pad(*indent)];
            let used = width(&l);
            all.extend(l);
            if r > 0 {
                all.push(t(" ".repeat(w - r - used)));
                all.extend(cut(right, r));
            }
            out.push(line(all));
        }
        Block::Raw { gutter, spans, bg, indent } => {
            let g = width(gutter) + usize::from(*indent);
            let room = w.saturating_sub(g).max(4);
            let parts = if sp.fold { hard(spans, room) } else { vec![cut(&skip(spans, sp.shift), room)] };
            for (i, p) in parts.into_iter().enumerate() {
                let mut all = vec![pad(*indent)];
                if i == 0 {
                    all.extend(gutter.iter().cloned())
                } else {
                    all.push(t(" ".repeat(width(gutter))))
                }
                let n = width(&p);
                all.extend(p);
                if bg.is_some() {
                    all.push(t(" ".repeat(room.saturating_sub(n))));
                    all.iter_mut().skip(1).for_each(|s| s.look.bg = s.look.bg.or(*bg));
                }
                out.push(line(all));
            }
        }
        Block::Pic { src, alt, link, indent, want } => match (sp.size)(src) {
            Some(size) => {
                let (cols, rows) = place(size, *want, width_.saturating_sub(*indent), sp.height, sp.cell);
                for row in 0..rows {
                    let blank = Span { text: " ".repeat(usize::from(cols)), link: link.clone(), ..Span::default() };
                    out.push(Line {
                        spans: vec![pad(*indent), blank],
                        pics: vec![Shown { src: src.clone(), col: *indent, cols, rows, row }],
                        ..Line::default()
                    });
                }
            }
            None => {
                let mut s = c(format!("[{}]", if alt.is_empty() { "picture" } else { alt }), GREY);
                s.link = link.clone();
                out.push(line(cut(&[pad(*indent), s], w)));
            }
        },
        Block::Side { src, cols, rows, body } => {
            let from = out.len();
            for b in body {
                lay(b, sp, width_.saturating_sub(cols + 2), out);
            }
            // (small faces in a line keep their place: they are part of the text)
            while out.len() - from < usize::from(*rows) {
                out.push(Line::default());
            }
            for (i, l) in out[from..].iter_mut().enumerate() {
                l.moved(cols + 2);
                if i < usize::from(*rows) {
                    l.pics.push(Shown { src: src.clone(), col: 0, cols: *cols, rows: *rows, row: i as u16 });
                }
            }
        }
    }
}

/// A picture as part of a line of words: columns, when it is low enough.
fn low(size: (u32, u32), want: Want, room: u16, cell: (u16, u16)) -> Option<u16> {
    let (w, h) = pixels(size, want, room, cell);
    let high = f64::from(cell.1);
    (h <= high * 1.7).then(|| ((w * (high / h).min(1.0) / f64::from(cell.0)).round() as u16).clamp(1, room.max(1)))
}

/// Words with pictures among them: small ones in the line, large ones on
/// their own, beside each other while there is room.
fn words(spans: &[Span], sp: &Space, width_: u16, (indent, hang, bars, mid): (u16, u16, u16, bool), out: &mut Vec<Line>) {
    let before = indent + 2 * bars;
    let room = width_.saturating_sub(before).max(4);
    let lead = || {
        let mut all = vec![t(" ".repeat(usize::from(indent)))];
        all.extend((0..bars).map(|_| c("▎ ", FAINT)));
        all
    };
    let free = |n: usize| if mid { usize::from(room).saturating_sub(n) / 2 } else { 0 };
    let text = |flow: &mut Vec<Span>, out: &mut Vec<Line>| {
        let flow = std::mem::take(flow);
        if flow.iter().all(|s| s.text.trim_matches([' ', '\n']).is_empty()) {
            return;
        }
        for (i, mut l) in wrap(&flow, usize::from(room), usize::from(hang)).into_iter().enumerate() {
            let mut all = lead();
            all.push(t(" ".repeat(free(width(&l)) + if i > 0 { usize::from(hang) } else { 0 })));
            all.append(&mut l);
            out.push(Line { spans: all, ..Line::default() });
        }
    };
    let large = |shelf: &mut Vec<(Shown, Option<Arc<str>>)>, out: &mut Vec<Line>| {
        let mut rest = std::mem::take(shelf).into_iter().peekable();
        while let Some(first) = rest.next() {
            let mut used = first.0.cols;
            let mut row = vec![first];
            while let Some(p) = rest.next_if(|p| used + 1 + p.0.cols <= room) {
                used += 1 + p.0.cols;
                row.push(p);
            }
            for y in 0..row.iter().map(|p| p.0.rows).max().unwrap_or(0) {
                let mut l = Line { spans: lead(), ..Line::default() };
                l.spans.push(t(" ".repeat(free(usize::from(used)))));
                let mut x = before + free(usize::from(used)) as u16;
                for (p, link) in &row {
                    let blank = "\u{a0}".repeat(usize::from(p.cols));
                    if y < p.rows {
                        l.pics.push(Shown { col: x, row: y, ..p.clone() });
                        l.spans.push(Span { text: blank, link: link.clone(), ..Span::default() });
                    } else {
                        l.spans.push(t(blank));
                    }
                    l.spans.push(t(" "));
                    x += p.cols + 1;
                }
                l.spans.pop();
                out.push(l);
            }
        }
    };
    let (mut flow, mut shelf) = (Vec::new(), Vec::new());
    for s in spans {
        let Some((want, src, to)) = s.link.as_deref().and_then(split_pic) else {
            if shelf.is_empty() {
                flow.push(s.clone());
            } else if s.text.contains('\n') || !s.text.trim().is_empty() {
                large(&mut shelf, out);
                // (the picture has ended its line already)
                flow.push(Span { text: s.text.trim_start_matches(' ').strip_prefix('\n').unwrap_or(&s.text).to_string(), ..s.clone() });
            }
            continue;
        };
        let link = (!to.is_empty()).then(|| Arc::from(to));
        match (sp.size)(src) {
            Some(size) => match low(size, want, room, sp.cell) {
                Some(cols) => {
                    large(&mut shelf, out);
                    flow.push(Span { text: "\u{a0}".repeat(usize::from(cols)), link: Some(format!("face:{src}|{to}").into()), ..Span::default() });
                }
                None => {
                    text(&mut flow, out);
                    let (cols, rows) = place(size, want, room, sp.height, sp.cell);
                    shelf.push((Shown { src: src.into(), col: 0, cols, rows, row: 0 }, link));
                }
            },
            None => {
                large(&mut shelf, out);
                flow.push(Span { link, ..s.clone() });
            }
        }
    }
    large(&mut shelf, out);
    text(&mut flow, out);
}

/// The least and the most columns a cell has use for.
fn wanted(cell: &Cell, sp: &Space) -> (usize, usize) {
    let (mut least, mut most) = (1, 1);
    for (b, _) in &cell.blocks {
        let (a, z) = match b {
            Block::Text { spans, indent, bars, .. } => {
                let (mut a, mut z, mut line) = (1, 1, 0);
                for s in spans {
                    if let Some((want, src, _)) = s.link.as_deref().and_then(split_pic)
                        && let Some(size) = (sp.size)(src)
                    {
                        let n = usize::from(low(size, want, sp.width, sp.cell).unwrap_or_else(|| place(size, want, sp.width, sp.height, sp.cell).0));
                        a = a.max(n.min(12));
                        line += n;
                        z = z.max(line);
                        continue;
                    }
                    for (i, l) in s.text.split('\n').enumerate() {
                        line = if i > 0 { 0 } else { line } + l.width();
                        z = z.max(line);
                        a = a.max(l.split(' ').map(|w| w.width()).max().unwrap_or(0).min(20));
                    }
                }
                let more = usize::from(indent + 2 * bars);
                (a + more, z + more)
            }
            Block::Raw { gutter, spans, indent, .. } => (12, width(gutter) + width(spans) + usize::from(*indent)),
            Block::Gap | Block::Rule => (1, 1),
            _ => (12, usize::from(sp.width)),
        };
        (least, most) = (least.max(a), most.max(z));
    }
    (least, most)
}

/// The columns' widths: what each has use for, or a fair part when there is not enough room.
fn columns(rows: &[Vec<Cell>], n: usize, sp: &Space, all: usize) -> Vec<usize> {
    let mut want = vec![(1, 1); n];
    let mut part = vec![None; n];
    for (i, cell) in rows.iter().flat_map(|r| r.iter().enumerate()) {
        let (a, z) = wanted(cell, sp);
        want[i] = (want[i].0.max(a), want[i].1.max(z));
        part[i] = part[i].or(cell.percent);
    }
    for (w, p) in want.iter_mut().zip(&part) {
        if let Some(p) = p {
            let x = (all * *p as usize / 100).max(1);
            *w = (x.min(w.0.max(8)), x);
        }
    }
    if want.iter().map(|w| w.1).sum::<usize>() <= all {
        return want.iter().map(|w| w.1).collect();
    }
    let least: usize = want.iter().map(|w| w.0).sum();
    if least >= all {
        return want.iter().map(|w| (w.0 * all / least).max(1)).collect();
    }
    let more: usize = want.iter().map(|w| w.1.saturating_sub(w.0)).sum::<usize>().max(1);
    want.iter().map(|w| w.0 + w.1.saturating_sub(w.0) * (all - least) / more).collect()
}

fn grid(rows: &[Vec<Cell>], head: bool, sp: &Space, w: u16, out: &mut Vec<Line>) {
    let n = rows.iter().map(Vec::len).max().unwrap_or(0);
    let all = usize::from(w).saturating_sub(3 * n.saturating_sub(1));
    // no room for columns: one under the other
    if n > 1 && all < 10 * n {
        for cell in rows.iter().flatten().filter(|c| !c.blocks.is_empty()) {
            out.extend(layout(&cell.blocks, &Space { width: w, ..*sp }));
        }
        return;
    }
    let wide = columns(rows, n, sp, all);
    let laid: Vec<Vec<Vec<Line>>> =
        rows.iter().map(|r| r.iter().zip(&wide).map(|(cell, w)| layout(&cell.blocks, &Space { width: *w as u16, ..*sp })).collect()).collect();
    let ruled = laid.iter().flatten().any(|c| c.len() > 1);
    let line = wide.iter().map(|w| "─".repeat(*w)).collect::<Vec<_>>().join("─┼─");
    for (y, (row, cells)) in laid.into_iter().zip(rows).enumerate() {
        if y == 1 && head || y > 0 && ruled {
            out.push(Line { spans: vec![c(line.clone(), FAINT)], ..Line::default() });
        }
        let high = row.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let mut row: Vec<_> = row.into_iter().map(Vec::into_iter).collect();
        for _ in 0..high {
            let mut l = Line::default();
            let mut x = 0;
            for (i, w) in wide.iter().enumerate() {
                let mut part = row.get_mut(i).and_then(Iterator::next).unwrap_or_default();
                // (spaces a line ends with do not count when it is put to the right)
                let free = w.saturating_sub(width(&part.spans));
                match cells.get(i).map_or(Align::Left, |c| c.align) {
                    Align::Left => {}
                    Align::Middle => part.moved(free as u16 / 2),
                    Align::Right => part.moved(free as u16),
                }
                part.spans = cut(&part.spans, *w);
                part.pics.retain(|p| usize::from(p.col + p.cols) <= *w);
                let have = width(&part.spans);
                part.spans.push(t(" ".repeat(w - have.min(*w))));
                part.shift(x);
                l.spans.append(&mut part.spans);
                l.pics.append(&mut part.pics);
                if i == 0 {
                    l.item = part.item;
                } else {
                    l.also.push((x, part.item));
                }
                l.also.append(&mut part.also);
                if i + 1 < n {
                    l.spans.push(c(" │ ", FAINT));
                }
                x += *w as u16 + 3;
            }
            out.push(l);
        }
    }
}

/// Cut at exactly `w` columns, spaces and all.
fn hard(spans: &[Span], w: usize) -> Vec<Vec<Span>> {
    let mut rest = spans.to_vec();
    let mut out = Vec::new();
    while width(&rest) > w {
        let mut line = Vec::new();
        let mut used = 0;
        for s in &rest {
            let mut text = String::new();
            for ch in s.text.chars() {
                let n = ch.to_string().width();
                if used + n > w {
                    used = w;
                    break;
                }
                used += n;
                text.push(ch);
            }
            line.push(Span { text, ..s.clone() });
            if used >= w {
                break;
            }
        }
        let n = width(&line).max(1);
        out.push(line);
        rest = skip(&rest, n);
    }
    out.push(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(l: &[Vec<Span>]) -> Vec<String> {
        l.iter().map(|l| l.iter().map(|s| s.text.as_str()).collect()).collect()
    }

    #[test]
    fn words_through_several_looks_stay_whole() {
        let s = [t("one "), b("two"), t(", three four")];
        assert_eq!(words(&wrap(&s, 8, 0)), ["one two,", "three", "four"]);
        assert_eq!(words(&wrap(&s, 10, 4)), ["one two,", "three", "four"]);
        assert_eq!(words(&wrap(&[t("abcdefghij k")], 6, 0)), ["abcdef", "ghij k"]);
        assert_eq!(words(&wrap(&[t("a\nb")], 6, 0)), ["a", "b"]);
    }

    #[test]
    fn rows_are_as_wide_as_the_window() {
        let sp = Space { width: 20, height: 10, cell: (10, 20), shift: 0, fold: false, size: &|_| Some((100, 100)) };
        let mut d = Doc::new("x");
        d.row("/a", vec![t("a long name that is cut")], vec![grey("3 d")]);
        d.put(Block::Side { src: "p".into(), cols: 4, rows: 2, body: vec![Block::Text { spans: vec![t("hi")], indent: 0, hang: 0, bars: 0, mid: false }] });
        d.put(Block::Pic { src: "p".into(), alt: String::new(), link: None, indent: 2, want: Want::default() });
        let l = layout(&d.blocks, &sp);
        let text: Vec<String> = l.iter().map(|l| l.spans.iter().map(|s| s.text.as_str()).collect()).collect();
        assert_eq!(text[0], "a long name th…  3 d");
        assert_eq!(text[1], "      hi");
        assert_eq!(l[2].pics.first().map(|p| p.row), Some(1));
        assert_eq!(l[3].pics, [Shown { src: "p".into(), col: 2, cols: 10, rows: 5, row: 0 }]);
        assert_eq!(l.len(), 8);
        assert!(l.iter().all(|l| l.item == Some(0)));
    }

    #[test]
    fn code_moves_sideways_or_folds() {
        let raw = Block::Raw { gutter: vec![t("1 ")], spans: vec![t("abcdefghijkl")], bg: None, indent: 0 };
        let text = |shift, fold| {
            let sp = Space { width: 8, height: 9, cell: (1, 1), shift, fold, size: &|_| None };
            layout(&[(raw.clone(), None)], &sp).iter().map(|l| l.spans.iter().map(|s| s.text.as_str()).collect::<String>()).collect::<Vec<_>>()
        };
        assert_eq!(text(0, false), ["1 abcde…"]);
        assert_eq!(text(6, false), ["1 ghijkl"]);
        assert_eq!(text(0, true), ["1 abcdef", "  ghijkl"]);
    }
}
