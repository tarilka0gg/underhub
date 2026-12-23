//! Every page, by its address on github.com: what is asked of the API and
//! what is shown of the answer. Pages are made on worker threads.

mod actions;
mod admin;
mod insights;
mod people;
pub mod repo;
mod talk;

use crate::doc::*;
use crate::gh::{Client, Fail, Json as _, Res, dec, enc};
use crate::icon;
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

/// Ask several things at once; a failure of one is its own.
macro_rules! together {
    ($($n:ident = $e:expr),+ $(,)?) => {
        let ($($n),+) = std::thread::scope(|s| {
            $(let $n = s.spawn(|| $e);)+
            ($($n.join().unwrap_or_else(|_| Err($crate::gh::Fail::Net("a part of the page failed".into())))),+)
        });
    };
}
pub(crate) use together;

pub const FULL: &str = "application/vnd.github.full+json";

/// An address in parts.
pub struct Ask<'a> {
    pub c: &'a Client,
    pub path: Vec<String>,
    pub query: Vec<(String, String)>,
    /// The next page of the list, as the last one named it.
    pub next: Option<&'a str>,
    pub route: &'a str,
}

impl Ask<'_> {
    pub fn q(&self, name: &str) -> &str {
        self.query.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v)
    }

    /// This page with one thing changed (a sort, a filter).
    pub fn with(&self, name: &str, value: &str) -> String {
        let mut q: Vec<(String, String)> = self.query.iter().filter(|(k, _)| k != name).cloned().collect();
        if !value.is_empty() {
            q.push((name.into(), value.into()));
        }
        let path = self.route.split(['?', '#']).next().unwrap_or("/");
        if q.is_empty() { path.into() } else { format!("{path}?{}", q.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect::<Vec<_>>().join("&")) }
    }
}

pub fn parts(route: &str) -> (Vec<String>, Vec<(String, String)>) {
    let route = route.split('#').next().unwrap_or("");
    let (path, query) = route.split_once('?').unwrap_or((route, ""));
    let query =
        query.split('&').filter(|p| !p.is_empty()).map(|p| p.split_once('=').unwrap_or((p, ""))).map(|(k, v)| (dec(k), dec(&v.replace('+', " ")))).collect();
    (path.split('/').filter(|p| !p.is_empty()).map(dec).collect(), query)
}

/// The page of a web address, None when it is not GitHub's.
pub fn route_of(url: &str) -> Option<String> {
    if url.starts_with('/') {
        return Some(url.to_string());
    }
    let r = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
    let r = r.strip_prefix("www.").unwrap_or(r);
    if let Some(g) = r.strip_prefix("gist.github.com/") {
        let id = g.split(['/', '#', '?']).rfind(|p| !p.is_empty())?;
        return Some(format!("/gist/{id}"));
    }
    let rest = r.strip_prefix("github.com").filter(|r| r.is_empty() || r.starts_with(['/', '?', '#']))?;
    // files and pictures people attached are no pages
    if rest.starts_with("/user-attachments/") || rest.contains("/releases/download/") || rest.contains("/raw/") || rest.contains("/archive/") {
        return None;
    }
    Some(if rest.is_empty() { "/".into() } else { rest.to_string() })
}

/// The web address of a page here.
pub fn web(route: &str) -> String {
    if route.contains("://") {
        return route.to_string();
    }
    if let Some(id) = route.strip_prefix("/gist/") {
        return format!("https://gist.github.com/{id}");
    }
    if route.starts_with("/gists") {
        return "https://gist.github.com/mine".into();
    }
    if route.starts_with("/repositories") {
        return "https://github.com/repos".into();
    }
    format!("https://github.com{route}")
}

pub fn load(c: &Client, route: &str, next: Option<&str>) -> Res<Doc> {
    let (path, query) = parts(route);
    let a = Ask { c, path: path.clone(), query, next, route };
    let p: Vec<&str> = path.iter().map(String::as_str).collect();
    let mut d = match p[..] {
        [] | ["dashboard"] => home(&a),
        ["notifications"] => inbox(&a),
        ["issues", ..] => talk::mine(&a, "issue"),
        ["pulls", ..] => talk::mine(&a, "pr"),
        ["search"] => search(&a),
        ["repositories"] => repo::mine(&a),
        ["new"] => repo::new(&a, ""),
        ["stars"] => people::stars(&a, &c.me),
        ["trending", ..] => trending(&a),
        ["explore"] => explore(&a),
        ["topics", t] => topic(&a, t),
        ["gists"] => people::gists(&a, ""),
        ["gists", who] => people::gists(&a, who),
        ["gist", id] => people::gist(&a, id),
        ["settings", ..] => admin::account(&a),
        ["organizations"] => people::orgs(&a),
        ["orgs", o, ..] => people::org(&a, o),
        ["users", u, "projects", n] => talk::project(&a, u, n, false),
        ["projects"] => talk::projects(&a, &c.me, false),
        ["discussions"] => talk::my_discussions(&a),
        ["marketplace" | "codespaces" | "copilot" | "sponsors" | "login" | "signup" | "features" | "about" | "enterprise" | "account" | "advisories", ..] => {
            Ok(elsewhere(route))
        }
        [who] => people::person(&a, who),
        [o, r, ref rest @ ..] => repo::page(&a, &format!("{o}/{}", r.strip_suffix(".git").unwrap_or(r)), rest),
    }?;
    d.finish();
    if c.half {
        // (not all is known yet: nothing to be done with it for a moment)
        d.acts.clear();
        d.items.iter_mut().for_each(|i| i.acts.clear());
        (d.next, d.again) = (None, None);
    }
    Ok(d)
}

pub fn new_repo() -> Do {
    repo::new_form("")
}
pub fn new_gist() -> Do {
    people::gist_form()
}

/// What GitHub offers in the browser only.
pub fn elsewhere(route: &str) -> Doc {
    let mut d = Doc::new("only on the web");
    d.say(vec![t("GitHub gives this page to browsers only.")]);
    d.gap();
    d.with(vec![act('\n', "open in the browser", Do::Browser(web(route)))], vec![c(format!("open {}", web(route)), BLUE)], vec![]);
    d
}

// ---------------------------------------------------------------- time

fn seconds(iso: &str) -> Option<i64> {
    let n = |a: usize, b: usize| iso.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    // days from the civil date (Howard Hinnant's)
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(days * 86400 + n(11, 13).unwrap_or(0) * 3600 + n(14, 16).unwrap_or(0) * 60 + n(17, 19).unwrap_or(0))
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// `days` ago as a date.
pub fn day(ago: i64) -> String {
    let z = now().div_euclid(86400) - ago + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{m:02}-{:02}", yoe + era * 400 + i64::from(m <= 2), doy - (153 * mp + 2) / 5 + 1)
}

/// As GitHub says it: `5 minutes ago`, `yesterday`, `last month`, `2 years ago`.
pub fn ago(iso: &str) -> String {
    let Some(at) = seconds(iso) else { return String::new() };
    let some = |n: i64, one: &str, many: &str| if n == 1 { one.to_string() } else { format!("{n} {many} ago") };
    match now() - at {
        s if s < 60 => "now".into(),
        s if s < 3600 => some(s / 60, "1 minute ago", "minutes"),
        s if s < 86400 => some(s / 3600, "1 hour ago", "hours"),
        s if s < 7 * 86400 => some(s / 86400, "yesterday", "days"),
        s if s < 30 * 86400 => some(s / (7 * 86400), "last week", "weeks"),
        s if s < 365 * 86400 => some(s / (30 * 86400), "last month", "months"),
        s => some(s / (365 * 86400), "last year", "years"),
    }
}

/// `Dec 22, 2026`.
pub fn date(iso: &str) -> String {
    let n = |a: usize, b: usize| iso.get(a..b).and_then(|x| x.parse::<usize>().ok()).unwrap_or(0);
    let m = ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][n(5, 7).min(12)];
    if m.is_empty() { String::new() } else { format!("{m} {}, {}", n(8, 10), n(0, 4)) }
}

/// From one time to another: `1 m 20 s`.
pub fn took(from: &str, to: &str) -> String {
    let (Some(a), b) = (seconds(from), seconds(to).unwrap_or_else(now)) else { return String::new() };
    let s = (b - a).max(0);
    if s < 60 {
        format!("{s} s")
    } else if s < 3600 {
        format!("{} m {} s", s / 60, s % 60)
    } else {
        format!("{} h {} m", s / 3600, s % 3600 / 60)
    }
}

/// 1234 as `1.2k`.
pub fn many(n: i64) -> String {
    match n {
        n if n < 1000 => n.to_string(),
        n if n < 100_000 => format!("{:.1}k", n as f64 / 1000.0).replace(".0k", "k"),
        n if n < 1_000_000 => format!("{}k", n / 1000),
        n => format!("{:.1}M", n as f64 / 1e6),
    }
}

pub fn bytes(n: i64) -> String {
    match n {
        n if n < 1024 => format!("{n} B"),
        n if n < 1 << 20 => format!("{:.1} KB", n as f64 / 1024.0),
        n if n < 1 << 30 => format!("{:.1} MB", n as f64 / f64::from(1 << 20)),
        n => format!("{:.2} GB", n as f64 / f64::from(1 << 30)),
    }
}

// ---------------------------------------------------------------- rows

pub fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or("")
}

pub fn lang_color(l: &str) -> Rgb {
    hex(match l {
        "Rust" => "dea584",
        "C" => "8a8a8a",
        "C++" => "f34b7d",
        "Go" => "00add8",
        "Python" => "3572a5",
        "JavaScript" => "f1e05a",
        "TypeScript" => "3178c6",
        "Shell" => "89e051",
        "Zig" => "ec915c",
        "Java" => "b07219",
        "Kotlin" => "a97bff",
        "HTML" => "e34c26",
        "CSS" => "663399",
        "Ruby" => "701516",
        "Lua" => "5060d0",
        "Nix" => "7e7eff",
        "Swift" => "f05138",
        "C#" => "178600",
        "PHP" => "4f5d95",
        "Assembly" => "6e4c13",
        "Makefile" => "427819",
        "Haskell" => "5e5086",
        "Dart" => "00b4ab",
        "Vim Script" => "199f4b",
        "Dockerfile" => "384d54",
        _ => "8b949e",
    })
}

/// A repository in a list, from REST or GraphQL.
pub fn repo_row(d: &mut Doc, v: &Value, short: bool) {
    let full = if v.s("full_name").is_empty() { v.s("nameWithOwner") } else { v.s("full_name") }.to_string();
    d.between();
    d.item(Item { go: Some(format!("/{full}")), ..Item::default() });
    for b_ in repo_card(v, short) {
        d.put(b_);
    }
    star_act(d, &full);
}

/// Name, what it is, language and counts.
pub fn repo_card(v: &Value, short: bool) -> Vec<Block> {
    let s = |a: &str, b: &str| if v.s(a).is_empty() { v.s(b).to_string() } else { v.s(a).to_string() };
    let n = |a: &str, b: &str| v.n(a).max(v.n(b));
    let full = s("full_name", "nameWithOwner");
    let name = if short { full.split('/').next_back().unwrap_or("").to_string() } else { full.clone() };
    let private = v.b("private") || v.b("isPrivate");
    let archived = v.b("archived") || v.b("isArchived");
    let mut left = vec![ic(if private { icon::LOCK } else { icon::REPO }, GREY), c(name, BLUE).bold(), t("  ")];
    left.push(pill(&format!("{}{}", if private { "Private" } else { "Public" }, if archived { " archive" } else { "" }), if archived { YELLOW } else { GREY }));
    let row = |left: Vec<Span>, indent| Block::Row { left, right: vec![], indent };
    let mut out = vec![row(left, 0)];
    if v.b("fork") || v.b("isFork") {
        let of = s("parent.full_name", "parent.nameWithOwner");
        out.push(row(vec![grey(if of.is_empty() { "Forked".into() } else { format!("Forked from {of}") })], 2));
    }
    if !v.s("description").is_empty() {
        out.push(row(vec![grey(v.s("description"))], 2));
    }
    let lang = if v.at("language").is_string() { v.s("language") } else { v.s("primaryLanguage.name") }.to_string();
    let mut last = Vec::new();
    if !lang.is_empty() {
        last.extend([c("● ", lang_color(&lang)), grey(format!("{lang}   "))]);
    }
    for (i, n) in [(icon::STAR, n("stargazers_count", "stargazerCount")), (icon::FORK, n("forks_count", "forkCount"))] {
        if n > 0 {
            last.push(grey(format!("{i} {}   ", many(n))));
        }
    }
    let at = ago(&s("pushed_at", "pushedAt"));
    if !at.is_empty() {
        last.push(grey(format!("Updated {at}")));
    }
    out.push(row(last, 2));
    out
}

fn star_act(d: &mut Doc, full: &str) {
    d.act_here('s', "Star", Do::Call(call("PUT", format!("user/starred/{full}"), Value::Null, format!("starred {full}"))));
    d.act_here('D', "Unstar", Do::Call(call("DELETE", format!("user/starred/{full}"), Value::Null, format!("unstarred {full}"))));
}

pub fn user_row(d: &mut Doc, v: &Value) {
    let login = v.s("login").to_string();
    d.between();
    d.item(Item { go: Some(format!("/{login}")), ..Item::default() });
    let mut name = Vec::new();
    if !v.s("name").is_empty() {
        name.extend([b(v.s("name")), t("  ")]);
    }
    name.push(if name.is_empty() { b(login.clone()) } else { grey(login.clone()) });
    if v.s("type") == "Organization" || v.s("__typename") == "Organization" {
        name.extend([t("  "), pill("Organization", GREY)]);
    }
    let about = [v.s("bio"), v.s("description")].iter().find(|s| !s.is_empty()).map_or_else(String::new, |s| s.replace('\n', " "));
    let more = if v.n("contributions") > 0 { format!("{} commits", many(v.n("contributions"))) } else { v.s("role_name").to_string() };
    let body = vec![Block::Row { left: name, right: vec![grey(more)], indent: 0 }, Block::Row { left: vec![grey(about)], right: vec![], indent: 0 }];
    d.put(Block::Side { src: face(v), cols: 4, rows: 2, body });
}

/// `1 commit`, `2.3k commits`.
pub fn plural(n: i64, one: &str) -> String {
    format!("{} {one}{}", many(n), if n == 1 { "" } else { "s" })
}

/// A small picture of someone: people are round, organizations square.
pub fn face(v: &Value) -> String {
    let url = if v.s("avatar_url").is_empty() { v.s("avatarUrl") } else { v.s("avatar_url") };
    let round = if v.s("type") == "Organization" || v.s("__typename") == "Organization" { "" } else { "#round" };
    if url.is_empty() {
        format!("https://github.com/ghost.png?size=80{round}")
    } else {
        format!("{url}{}s=80{round}", if url.contains('?') { "&" } else { "?" })
    }
}
/// The face and the name of someone, in a line.
pub fn who(v: &Value) -> Vec<Span> {
    let login = if v.s("login").is_empty() { "ghost" } else { v.s("login") };
    vec![mug(&face(v), format!("/{login}")), t(" "), b(login).to(format!("/{login}"))]
}

/// A commit's author, also one without an account.
fn committer(v: &Value) -> Vec<Span> {
    if v.s("author.login").is_empty() { vec![b(v.s("commit.author.name"))] } else { who(v.at("author")) }
}

pub fn commit_row(d: &mut Doc, v: &Value, repo: &str) {
    let sha = v.s("sha");
    let go = format!("/{repo}/commit/{sha}");
    d.between();
    let mut right = Vec::new();
    if v.n("commit.comment_count") > 0 {
        right.push(grey(format!("{} {}  ", icon::COMMENT, v.n("commit.comment_count"))));
    }
    if v.b("commit.verification.verified") {
        right.extend([pill("Verified", GREEN), t("  ")]);
    }
    right.push(grey(sha.get(..7).unwrap_or("")));
    d.row(go, title(first_line(v.s("commit.message")), ""), right);
    let mut left = committer(v);
    left.push(grey(format!(" committed {}", ago(v.s("commit.committer.date")))));
    d.sub(left);
}

/// The last commit of a file or a folder, as the title of its box.
pub fn last_commit(v: &Value, repo: &str) -> (Vec<Span>, Vec<Span>) {
    let sha = v.s("sha");
    let go = format!("/{repo}/commit/{sha}");
    let mut left = committer(v);
    left.push(t("  "));
    left.push(grey(first_line(v.s("commit.message"))).to(go.clone()));
    (left, vec![grey(sha.get(..7).unwrap_or("")).to(go), grey(format!(" · {}", ago(v.s("commit.committer.date"))))])
}

/// A list's end: nothing found, or more to come.
pub fn none(d: &mut Doc, what: &str) {
    if d.items.len() == d.before {
        d.say(vec![grey(what)]);
    }
}

// ---------------------------------------------------------------- home

fn home(a: &Ask) -> Res<Doc> {
    let c_ = a.c;
    let me = c_.me.to_string();
    let mut d = Doc::new("Dashboard");
    d.side_left = true;
    let feed = format!("users/{me}/received_events?per_page=50");
    let mut news = None;
    if a.next.is_none() {
        together!(
            work = c_.graphql(
                &format!("query($r:String!,$a:String!){{r:search(type:ISSUE,query:$r,first:5){{issueCount nodes{{...i}}}} a:search(type:ISSUE,query:$a,first:5){{issueCount nodes{{...i}}}}}} {}", talk::ISSUE),
                json!({ "r": format!("is:open is:pr review-requested:{me} archived:false"), "a": format!("is:open assignee:{me} archived:false sort:updated-desc") })
            ),
            repos = c_.get("user/repos?sort=pushed&per_page=20"),
            ev = c_.list(&feed),
        );
        let work = c_.soon(work);
        news = Some(c_.soon(ev));
        d.aside = true;
        d.line(vec![b("Top repositories")], vec![green(format!("{} New", icon::REPO), "act:n")]);
        d.gap();
        for r in repos?.as_array().into_iter().flatten() {
            let full = r.s("full_name");
            d.row(format!("/{full}"), vec![mug(&face(r.at("owner")), ""), t(format!(" {full}"))], vec![]);
        }
        d.row("/repositories", vec![grey("Show more")], vec![]);
        d.aside = false;
        d.act('n', "New repository", repo::new_form(""));
        d.name("Home", vec![]);
        if let Ok(w) = work {
            for (key, words, to) in [("r", "Review requests", "/pulls?tab=review-requested"), ("a", "Assigned to you", "/issues?tab=assigned")] {
                let n = w.n(&format!("{key}.issueCount"));
                if n > 0 {
                    d.open(vec![b(words), t(" "), count(&many(n))], vec![c("View all", BLUE).to(to)]);
                    w.a(&format!("{key}.nodes")).iter().for_each(|v| talk::issue_row(&mut d, v, true));
                    d.close();
                    d.gap();
                }
            }
        }
        d.line(vec![b("Feed")], vec![]);
        d.gap();
    }
    let (ev, next) = news.unwrap_or_else(|| c_.list(a.next.unwrap_or(&feed)))?;
    d.plain_box();
    events(&mut d, &ev);
    none(&mut d, if c_.half { "Loading…" } else { "Nothing here yet: follow people and star repositories." });
    d.close();
    d.next = next;
    Ok(d)
}

/// Lines of an activity feed; the same act on one thing by one person is one line.
pub fn events(d: &mut Doc, ev: &Value) {
    let mut last = (String::new(), 0);
    for e in ev.as_array().into_iter().flatten() {
        let repo = e.s("repo.name");
        let p = e.at("payload");
        let num = p.n("issue.number").max(p.n("pull_request.number")).max(p.n("number"));
        let title = if p.s("issue.title").is_empty() { p.s("pull_request.title") } else { p.s("issue.title") }.to_string();
        let on = |what: &str| if title.is_empty() { format!("{what} #{num}") } else { format!("{what} #{num} {title}") };
        let (words, go) = match e.s("type") {
            "WatchEvent" => ("starred".to_string(), format!("/{repo}")),
            "ForkEvent" => ("forked".into(), format!("/{}", p.s("forkee.full_name"))),
            "CreateEvent" => {
                (if p.s("ref_type") == "repository" { "created".into() } else { format!("created {} {} in", p.s("ref_type"), p.s("ref")) }, format!("/{repo}"))
            }
            "DeleteEvent" => (format!("deleted {} {} in", p.s("ref_type"), p.s("ref")), format!("/{repo}")),
            "PushEvent" => {
                let branch = p.s("ref").trim_start_matches("refs/heads/");
                (
                    format!("pushed to {branch} of"),
                    format!("/{repo}/compare/{}...{}", p.s("before").get(..12).unwrap_or(""), p.s("head").get(..12).unwrap_or("")),
                )
            }
            "IssuesEvent" => (on(p.s("action")) + " in", format!("/{repo}/issues/{num}")),
            "IssueCommentEvent" => (on("commented on") + " in", format!("/{repo}/issues/{num}#issuecomment-{}", p.n("comment.id"))),
            "PullRequestEvent" => (on(p.s("action")) + " in", format!("/{repo}/pull/{num}")),
            "PullRequestReviewEvent" => (on("reviewed") + " in", format!("/{repo}/pull/{num}")),
            "PullRequestReviewCommentEvent" => (on("commented on") + " in", format!("/{repo}/pull/{num}")),
            "ReleaseEvent" => (format!("released {} of", p.s("release.tag_name")), format!("/{repo}/releases/tag/{}", enc(p.s("release.tag_name")))),
            "PublicEvent" => ("made public".into(), format!("/{repo}")),
            "MemberEvent" => (format!("added {} to", p.s("member.login")), format!("/{repo}")),
            "CommitCommentEvent" => ("commented on a commit of".into(), format!("/{repo}/commit/{}", p.s("comment.commit_id"))),
            "GollumEvent" => ("edited the wiki of".into(), format!("/{repo}/wiki")),
            "DiscussionEvent" => {
                (format!("started a discussion ({}) in", p.s("discussion.title")), format!("/{repo}/discussions/{}", p.n("discussion.number")))
            }
            other => (other.trim_end_matches("Event").to_lowercase(), format!("/{repo}")),
        };
        let who = e.s("actor.login");
        let same = format!("{who} {words} {repo}");
        if last.0 == same {
            last.1 += 1;
            continue;
        }
        last = (same, 1);
        d.between();
        d.row(go, vec![mug(&face(e.at("actor")), format!("/{who}")), t(" "), b(who), grey(format!(" {words} ")), b(repo)], vec![grey(ago(e.s("created_at")))]);
        d.act_here('u', format!("go to {who}"), Do::Go(format!("/{who}")));
        d.act_here('p', format!("go to {repo}"), Do::Go(format!("/{repo}")));
    }
}

// ---------------------------------------------------------------- inbox

fn inbox(a: &Ask) -> Res<Doc> {
    let mut d = Doc::new("Notifications");
    let tab = a.q("query");
    for (i, name, k) in [(icon::INBOX, "Inbox", ""), (icon::LIST, "All", "all"), (icon::PEOPLE, "Participating", "participating")] {
        d.nav(i, name, if k.is_empty() { "/notifications".to_string() } else { format!("/notifications?query={k}") }, k == tab && a.q("repo").is_empty());
    }
    let from = match (a.q("repo"), tab) {
        ("", "all") => "notifications?all=true&per_page=50".to_string(),
        ("", "participating") => "notifications?participating=true&per_page=50".into(),
        ("", _) => "notifications?per_page=50".into(),
        (r, _) => format!("repos/{r}/notifications?per_page=50"),
    };
    let (v, next) = a.c.list(a.next.unwrap_or(&from))?;
    let all: Vec<&Value> = v.as_array().into_iter().flatten().collect();
    // the repositories they are of, those with most first
    let mut repos: Vec<(&str, usize)> = Vec::new();
    for n in &all {
        let full = n.s("repository.full_name");
        match repos.iter_mut().find(|r| r.0 == full) {
            Some(r) => r.1 += 1,
            None => repos.push((full, 1)),
        }
    }
    repos.sort_by_key(|r| std::cmp::Reverse(r.1));
    d.nav_head("Repositories");
    for (full, n) in repos.iter().take(20) {
        d.nav(icon::REPO, *full, format!("/notifications?repo={}", enc(full)), a.q("repo") == *full);
        d.nav.last_mut().expect("just added").count = n.to_string();
    }
    d.act('A', "Mark all as read", Do::Call(call("PUT", "notifications", json!({ "read": true }), "all read").ask("Mark everything as read?")));
    if a.next.is_none() {
        d.name(if tab == "all" { "All notifications" } else { "Inbox" }, vec![button(format!("{} Mark all as read", icon::CHECK), "act:A")]);
    }
    // (GitHub's page keeps those of a repository together too)
    let mut groups: Vec<(&str, Vec<&Value>)> = Vec::new();
    for n in all {
        let full = n.s("repository.full_name");
        match groups.iter_mut().find(|g| g.0 == full) {
            Some(g) => g.1.push(n),
            None => groups.push((full, vec![n])),
        }
    }
    for (full, list) in &groups {
        d.open(vec![mug(&face(list[0].at("repository.owner")), ""), t(" "), b(*full).to(format!("/{full}"))], vec![count(&list.len().to_string())]);
        for n in list {
            let id = n.s("id");
            let kind = n.s("subject.type");
            let num = n.s("subject.url").rsplit('/').next().unwrap_or("");
            let go = match kind {
                "Issue" => format!("/{full}/issues/{num}"),
                "PullRequest" => format!("/{full}/pull/{num}"),
                "Commit" => format!("/{full}/commit/{num}"),
                "Release" => format!("/{full}/releases"),
                "Discussion" => format!("/{full}/discussions?discussions_q={}", enc(n.s("subject.title"))),
                "CheckSuite" | "WorkflowRun" => format!("/{full}/actions"),
                "RepositoryVulnerabilityAlert" | "RepositoryDependabotAlertsThread" => format!("/{full}/security/dependabot"),
                "RepositoryInvitation" => "/settings/invitations".into(),
                _ => format!("/{full}"),
            };
            let what = match kind {
                "PullRequest" => icon::PULL,
                "Issue" => icon::ISSUE,
                "Discussion" => icon::TALK,
                "Release" => icon::TAG,
                "Commit" => icon::COMMIT,
                "CheckSuite" | "WorkflowRun" => icon::X,
                "RepositoryInvitation" => icon::MAIL,
                _ => icon::ALERT,
            };
            let unread = n.b("unread");
            let mut left = vec![c(if unread { "● " } else { "  " }, BLUE), ic(what, GREY)];
            left.extend(if unread { title(n.s("subject.title"), "") } else { vec![grey(n.s("subject.title"))] });
            if num.bytes().all(|b| b.is_ascii_digit()) && !num.is_empty() {
                left.push(grey(format!("  #{num}")));
            }
            d.row(go, left, vec![grey(format!("{}  ", n.s("reason").replace('_', " "))), grey(format!("{:>14}", ago(n.s("updated_at"))))]);
            d.act_here('m', "Mark as read", Do::Call(call("PATCH", format!("notifications/threads/{id}"), Value::Null, "read")));
            d.act_here('d', "Done", Do::Call(call("DELETE", format!("notifications/threads/{id}"), Value::Null, "done")));
            d.act_here(
                'U',
                "Unsubscribe",
                Do::Call(call("PUT", format!("notifications/threads/{id}/subscription"), json!({ "ignored": true }), "unsubscribed")),
            );
            d.act_here(
                'M',
                format!("Mark all of {full} as read"),
                Do::Call(call("PUT", format!("repos/{full}/notifications"), json!({}), format!("{full}: all read"))),
            );
        }
        d.close();
    }
    if groups.is_empty() {
        d.say(vec![b("All caught up!"), grey("  Nothing new.")]);
    }
    d.next = next;
    Ok(d)
}

// ---------------------------------------------------------------- search

const KINDS: [(&str, &str); 10] = [
    ("", "All"),
    ("repositories", "Repositories"),
    ("users", "Users"),
    ("orgs", "Organizations"),
    ("issues", "Issues"),
    ("pullrequests", "Pull requests"),
    ("code", "Code"),
    ("commits", "Commits"),
    ("discussions", "Discussions"),
    ("topics", "Topics"),
];

pub const REPO: &str = "fragment r on Repository{nameWithOwner description isPrivate isFork isArchived stargazerCount forkCount pushedAt primaryLanguage{name} parent{nameWithOwner}}";
const USER: &str = "fragment u on SearchResultItem{__typename ...on User{login name bio avatarUrl} ...on Organization{login name description avatarUrl}}";
const TALK: &str = "fragment d on Discussion{number title createdAt updatedAt isAnswered author{login} comments{totalCount} category{name emojiHTML} repository{nameWithOwner}}";

/// How many there are of a kind, written beside its filter.
fn counted(d: &mut Doc, kind: &str, n: i64) {
    let end = format!("&type={kind}");
    if let Some(x) = d.nav.iter_mut().find(|x| n > 0 && x.to.starts_with("/search?") && x.to.ends_with(&end)) {
        x.count = many(n);
    }
}

fn search(a: &Ask) -> Res<Doc> {
    let q = a.q("q").trim();
    if q.is_empty() || a.next.is_some() {
        return results(a);
    }
    // (each asked by itself, all at the same time: GitHub answers a joint question one part after another)
    let all = KINDS[0].0 == a.q("type");
    let ask = |kind: &str, q: String, n: &str| {
        a.c.soft_graphql(
            "query($k:SearchType!,$q:String!){search(type:$k,query:$q){repositoryCount userCount issueCount discussionCount}}",
            json!({ "k": kind, "q": q }),
        )
        .map(|v| v.n(&format!("search.{n}")))
    };
    let unless_all = |kind: &str, q: String, n: &str| if all { Ok(0) } else { ask(kind, q, n) };
    together!(
        d = results(a),
        users = ask("USER", format!("{q} type:user"), "userCount"),
        orgs = ask("USER", format!("{q} type:org"), "userCount"),
        repositories = unless_all("REPOSITORY", q.into(), "repositoryCount"),
        issues = unless_all("ISSUE", format!("{q} is:issue"), "issueCount"),
        pulls = unless_all("ISSUE", format!("{q} is:pr"), "issueCount"),
        talks = unless_all("DISCUSSION", q.into(), "discussionCount"),
    );
    let mut d = d?;
    for (kind, n) in [("users", users), ("orgs", orgs), ("repositories", repositories), ("issues", issues), ("pullrequests", pulls), ("discussions", talks)] {
        counted(&mut d, kind, n.unwrap_or(0));
    }
    Ok(d)
}

fn results(a: &Ask) -> Res<Doc> {
    let q = a.q("q").trim().to_string();
    let kind = a.q("type").to_string();
    let mut d = Doc::new(format!("Search: {q}"));
    let url = |k: &str| format!("/search?q={}{}", enc(&q), if k.is_empty() { String::new() } else { format!("&type={k}") });
    let sort = a.q("s").to_string();
    let filters = |d: &mut Doc| {
        d.nav_head("Filter by");
        for (k, name) in KINDS {
            let i = match k {
                "repositories" => icon::REPO,
                "users" => icon::PEOPLE,
                "orgs" => icon::ORG,
                "issues" => icon::ISSUE,
                "pullrequests" => icon::PULL,
                "code" => icon::CODE,
                "commits" => icon::COMMIT,
                "discussions" => icon::TALK,
                "topics" => icon::TAG,
                _ => icon::SEARCH,
            };
            d.nav(i, name, url(k), k == kind);
        }
        let mut f = vec![field("q", "Words and filters (language:rust stars:>100 user:name in:title is:open …)", Kind::Line).is(q.clone()).must()];
        f.push(field("type", "Kind", Kind::Pick(KINDS.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect())).is(kind.clone()));
        f.push(
            field(
                "s",
                "Order",
                pick(&[
                    ("", "best match"),
                    ("stars", "stars"),
                    ("updated", "last changed"),
                    ("forks", "forks"),
                    ("created", "newest"),
                    ("comments", "comments"),
                    ("followers", "followers"),
                ]),
            )
            .is(sort.clone()),
        );
        d.act(
            'f',
            "Filter and sort",
            Do::Form(Form { title: "Search".into(), fields: f, call: call("GET", "/search", Value::Null, ""), edit: None, goes: true }),
        );
    };
    if q.is_empty() {
        filters(&mut d);
        d.say(vec![b("Search GitHub")]);
        d.gap();
        d.say(vec![button(format!("{} Type what to look for", icon::SEARCH), "act:f")]);
        return Ok(d);
    }
    let sorted = |by: &[&str]| if by.contains(&sort.as_str()) { format!("{q} sort:{sort}-desc") } else { q.clone() };
    let gql = |kind: &str, q: String, frag: &str, spread: &str| {
        a.c.graphql(
            &format!("query($q:String!,$a:String){{search(type:{kind},query:$q,first:40,after:$a){{repositoryCount userCount issueCount discussionCount pageInfo{{hasNextPage endCursor}} nodes{{...{spread}}}}}}} {frag}"),
            json!({ "q": q, "a": a.next }),
        )
    };
    let more = |v: &Value| v.b("search.pageInfo.hasNextPage").then(|| v.s("search.pageInfo.endCursor").to_string());
    let found = |d: &mut Doc, n: i64| {
        if a.next.is_none() {
            d.line(vec![b(format!("{} results", many(n)))], vec![button(format!("{} Filter and sort", icon::FILTER), "act:f")]);
            d.gap();
        }
    };
    match kind.as_str() {
        "repositories" => {
            let v = gql("REPOSITORY", sorted(&["stars", "updated", "forks"]), REPO, "r")?;
            filters(&mut d);
            found(&mut d, v.n("search.repositoryCount"));
            v.a("search.nodes").iter().for_each(|r| repo_row(&mut d, r, false));
            d.next = more(&v);
        }
        "users" | "orgs" => {
            let by = if sort == "followers" { " sort:followers-desc" } else { "" };
            let v = gql("USER", format!("{q} type:{}{by}", if kind == "orgs" { "org" } else { "user" }), USER, "u")?;
            filters(&mut d);
            found(&mut d, v.n("search.userCount"));
            v.a("search.nodes").iter().for_each(|u| user_row(&mut d, u));
            d.next = more(&v);
        }
        "issues" | "pullrequests" => {
            let v = gql(
                "ISSUE",
                format!("{} is:{}", sorted(&["updated", "created", "comments"]), if kind == "issues" { "issue" } else { "pr" }),
                talk::ISSUE,
                "i",
            )?;
            filters(&mut d);
            found(&mut d, v.n("search.issueCount"));
            v.a("search.nodes").iter().for_each(|i| talk::issue_row(&mut d, i, true));
            d.next = more(&v);
        }
        "discussions" => {
            let v = gql("DISCUSSION", sorted(&["updated", "created"]), TALK, "d")?;
            filters(&mut d);
            found(&mut d, v.n("search.discussionCount"));
            v.a("search.nodes").iter().for_each(|i| talk::discussion_row(&mut d, i, true));
            d.next = more(&v);
        }
        "code" => {
            let (v, next) = a.c.list_as(a.next.unwrap_or(&format!("search/code?q={}&per_page=30", enc(&q))), "application/vnd.github.text-match+json")?;
            filters(&mut d);
            found(&mut d, v.n("total_count"));
            v.a("items").iter().for_each(|i| code_row(&mut d, i));
            d.next = next;
        }
        "commits" => {
            let (v, next) = a.c.list(a.next.unwrap_or(&format!("search/commits?q={}&per_page=40", enc(&q))))?;
            filters(&mut d);
            found(&mut d, v.n("total_count"));
            for i in v.a("items") {
                commit_row(&mut d, i, i.s("repository.full_name"));
                d.sub(vec![ic(icon::REPO, GREY), grey(i.s("repository.full_name"))]);
            }
            d.next = next;
        }
        "topics" => {
            let (v, next) = a.c.list(a.next.unwrap_or(&format!("search/topics?q={}&per_page=40", enc(&q))))?;
            filters(&mut d);
            found(&mut d, v.n("total_count"));
            for i in v.a("items") {
                d.between();
                d.row(format!("/topics/{}", i.s("name")), vec![c(format!(" {} ", i.s("name")), BLUE).on(dim(BLUE))], vec![]);
                d.sub(vec![grey(i.s("short_description"))]);
            }
            d.next = next;
        }
        _ => {
            let some = |kind: &str, q: String, first: u8, frag: &str, spread: &str| {
                a.c.graphql(
                    &format!("query($q:String!){{search(type:{kind},query:$q,first:{first}){{repositoryCount userCount issueCount discussionCount nodes{{...{spread}}}}}}} {frag}"),
                    json!({ "q": q }),
                )
            };
            together!(
                repos = some("REPOSITORY", q.clone(), 7, REPO, "r"),
                people = some("USER", q.clone(), 5, USER, "u"),
                issues = some("ISSUE", format!("{q} is:issue"), 5, talk::ISSUE, "i"),
                pulls = some("ISSUE", format!("{q} is:pr"), 5, talk::ISSUE, "i"),
                talks = some("DISCUSSION", q.clone(), 3, TALK, "d"),
            );
            filters(&mut d);
            for (k, v, total, title, to) in [
                ("r", repos?, "repositoryCount", "Repositories", "repositories"),
                ("u", people?, "userCount", "People and organizations", "users"),
                ("i", issues?, "issueCount", "Issues", "issues"),
                ("p", pulls?, "issueCount", "Pull requests", "pullrequests"),
                ("d", talks?, "discussionCount", "Discussions", "discussions"),
            ] {
                let nodes = v.a("search.nodes");
                if nodes.is_empty() {
                    continue;
                }
                let n = v.n(&format!("search.{total}"));
                if k != "u" {
                    counted(&mut d, to, n);
                }
                if !d.blocks.is_empty() {
                    d.gap();
                }
                d.open(vec![b(title), t(" "), count(&many(n))], vec![c("View all", BLUE).to(url(to))]);
                for x in nodes {
                    match k {
                        "r" => repo_row(&mut d, x, false),
                        "u" => user_row(&mut d, x),
                        "d" => talk::discussion_row(&mut d, x, true),
                        _ => talk::issue_row(&mut d, x, true),
                    }
                }
                d.close();
            }
            // (code is a search of its own: GitHub takes up to ten seconds for it)
        }
    }
    if d.items.is_empty() {
        d.say(vec![b("Your search did not match anything.")]);
    }
    Ok(d)
}

fn code_row(d: &mut Doc, v: &Value) {
    let (repo, path) = (v.s("repository.full_name"), v.s("path"));
    let branch = v.s("url").split("ref=").nth(1).unwrap_or("HEAD");
    d.between();
    d.row(
        format!("/{repo}/blob/{branch}/{}", crate::gh::enc_path(path)),
        vec![mug(&face(v.at("repository.owner")), ""), t(" "), t(repo), grey(" · "), c(path, BLUE).bold()],
        vec![],
    );
    let lang = crate::code::of_file(path);
    for m in v.a("text_matches").iter().take(1) {
        for l in crate::code::highlight(&lang, m.s("fragment")).into_iter().filter(|l| width(l) > 0).take(4) {
            d.put(Block::Raw { gutter: vec![t("    ")], spans: l, bg: None, indent: 0 });
        }
    }
}

// ---------------------------------------------------------------- explore

fn explore_nav(d: &mut Doc, here: &str) {
    for (i, name, to) in [(icon::TELESCOPE, "Explore", "/explore"), (icon::FLAME, "Trending", "/trending"), (icon::STAR, "Your stars", "/stars")] {
        d.nav(i, name, to, name == here);
    }
    d.nav_head("Languages");
    for l in ["Rust", "C", "C++", "Zig", "Go", "Python", "TypeScript", "JavaScript", "Shell", "Java", "Kotlin", "Lua", "Haskell", "Nix"] {
        let low = l.to_lowercase();
        d.nav('●', l, format!("/trending/{}?since=weekly", enc(&low)), here == low);
        d.nav.last_mut().expect("just added").icon = Some(('●', lang_color(l)));
    }
    d.nav_head("Topics");
    for x in ["terminal", "tui", "cli", "linux", "gentoo", "wayland", "compiler", "gpu", "kernel", "containers", "security", "machine-learning", "emulator"] {
        d.nav(icon::TAG, x, format!("/topics/{x}"), here == x);
    }
}

fn explore(a: &Ask) -> Res<Doc> {
    let mut d = Doc::new("Explore");
    explore_nav(&mut d, "Explore");
    if a.next.is_none() {
        d.name("Explore repositories", vec![c("Trending", BLUE).to("/trending")]);
        d.say(vec![grey("New this month and most starred")]);
        d.gap();
    }
    list_repos(a, &mut d, &format!("created:>{} sort:stars-desc", day(31)))?;
    Ok(d)
}

/// GitHub has no API for its trending page: the most starred of the
/// repositories made lately, which is close to it.
fn trending(a: &Ask) -> Res<Doc> {
    let lang = a.path.get(1).cloned().unwrap_or_default();
    let since = if a.q("since").is_empty() { "weekly" } else { a.q("since") };
    let mut d = Doc::new(if lang.is_empty() { "Trending".into() } else { format!("Trending: {lang}") });
    let mut since_row = Vec::new();
    for (k, name) in [("daily", "Today"), ("weekly", "This week"), ("monthly", "This month")] {
        let on = k == since;
        since_row.extend([if on { button(name, a.with("since", k)) } else { grey(format!(" {name} ")).to(a.with("since", k)) }, t(" ")]);
    }
    explore_nav(&mut d, if lang.is_empty() { "Trending" } else { &lang });
    if a.next.is_none() {
        d.name("Trending", since_row);
    }
    let made = day(match since {
        "daily" => 2,
        "monthly" => 31,
        _ => 8,
    });
    let q = format!("created:>{made} sort:stars-desc{}", if lang.is_empty() { String::new() } else { format!(" language:\"{lang}\"") });
    list_repos(a, &mut d, &q)?;
    Ok(d)
}

fn topic(a: &Ask, name: &str) -> Res<Doc> {
    let mut d = Doc::new(format!("Topic: {name}"));
    let s = a.q("s").to_string();
    explore_nav(&mut d, name);
    if a.next.is_none() {
        let one = |k: &str, w: &str| if k == s { button(w, a.with("s", k)) } else { grey(format!(" {w} ")).to(a.with("s", k)) };
        d.name(format!("# {name}"), vec![one("", "Most stars"), t(" "), one("updated", "Recently updated")]);
    }
    list_repos(a, &mut d, &format!("topic:{name} sort:{}-desc", if s.is_empty() { "stars" } else { &s }))?;
    Ok(d)
}

fn list_repos(a: &Ask, d: &mut Doc, q: &str) -> Res<()> {
    let v = a.c.graphql(
        &format!("query($q:String!,$a:String){{search(type:REPOSITORY,query:$q,first:40,after:$a){{pageInfo{{hasNextPage endCursor}} nodes{{...r}}}}}} {REPO}"),
        json!({ "q": q, "a": a.next }),
    )?;
    v.a("search.nodes").iter().for_each(|r| repo_row(d, r, false));
    d.next = v.b("search.pageInfo.hasNextPage").then(|| v.s("search.pageInfo.endCursor").to_string());
    none(d, "nothing found");
    Ok(())
}

/// The next page of a GraphQL list at `path`.
pub fn cursor(v: &Value, path: &str) -> Option<String> {
    v.b(&format!("{path}.pageInfo.hasNextPage")).then(|| v.s(&format!("{path}.pageInfo.endCursor")).to_string())
}

/// 404 as an empty answer: a repository without a README, an off feature.
pub fn maybe(r: Res<Value>) -> Res<Value> {
    match r {
        Err(Fail::Http(404 | 403 | 409 | 410 | 451, _)) => Ok(Value::Null),
        r => r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_links_are_pages_and_others_are_not() {
        assert_eq!(route_of("https://github.com/a/b/issues/3#x").as_deref(), Some("/a/b/issues/3#x"));
        assert_eq!(route_of("github.com").as_deref(), Some("/"));
        assert_eq!(route_of("https://gist.github.com/me/abc123").as_deref(), Some("/gist/abc123"));
        for no in ["https://github.community/x", "https://docs.github.com/en", "https://github.com/a/b/releases/download/v1/x.tar", "https://a.b/github.com/x"]
        {
            assert_eq!(route_of(no), None, "{no}");
        }
        assert_eq!(web("/gist/ab"), "https://gist.github.com/ab");
        let (p, q) = parts("/search?q=a%20b+c&type=code#z");
        assert_eq!((p, q), (vec!["search".to_string()], vec![("q".into(), "a b c".into()), ("type".into(), "code".into())]));
    }

    #[test]
    fn times() {
        assert_eq!(seconds("1970-01-02T00:00:01Z"), Some(86401));
        assert_eq!(seconds("2026-12-22T22:00:00Z"), Some(1_797_976_800));
        assert_eq!(took("2026-01-01T00:00:00Z", "2026-01-01T00:01:20Z"), "1 m 20 s");
        assert_eq!(day(0).len(), 10);
        assert_eq!(seconds(&day(0)).map(|s| s / 86400), Some(now() / 86400));
        assert_eq!(date("2026-12-02T1"), "Dec 2, 2026");
        assert_eq!((many(999), many(1000), many(12345), many(2_500_000)), ("999".into(), "1k".into(), "12.3k".into(), "2.5M".into()));
    }
}
