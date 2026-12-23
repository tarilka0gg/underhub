//! What stands under Insights: who did how much, when, and who looks at it.

use super::repo::{frame, info, owner};
use super::*;
use crate::chart::{BAR, Chart, Plot, UP};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

pub fn nav(d: &mut Doc, full: &str, here: &str) {
    for (i, name, to) in [
        (icon::PULSE, "Pulse", "pulse"),
        (icon::PERSON, "Contributors", "graphs/contributors"),
        (icon::TALK, "Community", "community"),
        (icon::SORT, "Traffic", "graphs/traffic"),
        (icon::COMMIT, "Commits", "graphs/commit-activity"),
        (icon::CODE, "Code frequency", "graphs/code-frequency"),
        (icon::PACKAGE, "Dependency graph", "network/dependencies"),
        (icon::TABLE, "Network", "network"),
        (icon::FORK, "Forks", "forks"),
        (icon::PLAY, "Actions usage metrics", "actions/metrics/usage"),
        (icon::CLOCK, "Actions performance metrics", "actions/metrics/performance"),
    ] {
        d.nav(i, name, format!("/{full}/{to}"), name == here);
    }
}

fn start(r: &Value, full: &str, name: &str) -> Doc {
    let mut d = Doc::new("");
    frame(&mut d, r, "Insights");
    d.title = format!("{full} · {}", name.to_lowercase());
    nav(&mut d, full, name);
    d
}

/// A day, from seconds since 1970, as `Nov 2, 2026`.
fn on(seconds: i64) -> String {
    date(&day(now().div_euclid(86400) - seconds.div_euclid(86400)))
}
fn short(date: &str) -> String {
    date.split(',').next().unwrap_or("").to_string()
}

/// 4406 as 4,406.
fn commas(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// `2026-11-22T00:00:00Z`
fn stamp(seconds: i64) -> String {
    let s = seconds.rem_euclid(86400);
    format!("{}T{:02}:{:02}:{:02}Z", day(now().div_euclid(86400) - seconds.div_euclid(86400)), s / 3600, s / 60 % 60, s % 60)
}

/// GitHub counts when first asked, and answers with nothing until it has.
fn counting(d: &mut Doc, v: &Value) -> bool {
    if v.as_array().is_some_and(|v| !v.is_empty()) {
        return false;
    }
    d.plain_box();
    if v.is_object() {
        d.line(vec![ic(icon::SYNC, YELLOW), t("GitHub is counting. The chart comes by itself in a few seconds.")], vec![]);
        d.again = Some(4);
    } else {
        d.line(vec![grey("There is nothing to count here, or you may not see it.")], vec![]);
    }
    d.close();
    true
}

fn chart(labels: Vec<String>, plot: Plot, top: i64, word: &'static str, rows: u16) -> Block {
    Block::Chart { chart: Arc::new(Chart { labels, plot, top, word }), rows }
}

const PERIODS: [(&str, &str, i64); 6] = [
    ("", "All", 100_000),
    ("1", "Last month", 31),
    ("3", "Last 3 months", 92),
    ("6", "Last 6 months", 183),
    ("12", "Last 12 months", 365),
    ("24", "Last 24 months", 730),
];

/// GitHub's numbers leave out who a bot is (Copilot, Dependabot). The commits of
/// the weeks it had the largest part in tell: it is the one who made as many there.
fn nameless(a: &Ask, full: &str, v: &Value) -> HashMap<usize, Value> {
    const WEEK: i64 = 7 * 86400;
    let list = v.as_array().map_or(&[][..], Vec::as_slice);
    let mut all: HashMap<i64, i64> = HashMap::new();
    for w in list.iter().flat_map(|p| p.a("weeks")) {
        *all.entry(w.n("w")).or_default() += w.n("c");
    }
    let known: std::collections::HashSet<&str> = list.iter().map(|p| p.s("author.login")).collect();
    let one = |p: &Value| -> Option<Value> {
        let mut weeks: Vec<(i64, i64)> = p.a("weeks").iter().filter(|w| w.n("c") > 0).map(|w| (w.n("w"), w.n("c"))).collect();
        weeks.retain(|w| all[&w.0] <= 1500);
        weeks.sort_by_key(|w| (-w.1 * 1000 / all[&w.0].max(1), -w.0));
        weeks.truncate(3);
        // (a hundred commits at most in one answer: a full week is asked for in pieces)
        let (mut q, mut n) = (String::new(), 0);
        for (i, (w, _)) in weeks.iter().enumerate() {
            let parts = (all[w] / 25 + 1).min(42);
            if i > 0 && n + parts > 42 {
                weeks.truncate(i);
                break;
            }
            n += parts;
            for k in 0..parts {
                let _ = write!(
                    q,
                    " w{i}_{k}:history(first:100,since:\"{}\",until:\"{}\"){{nodes{{parents{{totalCount}} authors(first:5){{nodes{{name avatarUrl user{{login databaseId}}}}}}}}}}",
                    stamp(w + WEEK * k / parts),
                    stamp(w + WEEK * (k + 1) / parts - 1)
                );
            }
        }
        let q = format!("query($o:String!,$r:String!){{repository(owner:$o,name:$r){{defaultBranchRef{{target{{...on Commit{{{q}}}}}}}}}}}");
        let got = a.c.graphql_once(&q, owner(full)).ok()?;
        // (by number too: Copilot has two accounts of one name)
        let mut found: Found = HashMap::new();
        for (key, h) in got.at("repository.defaultBranchRef.target").as_object()? {
            let i: usize = key[1..].split('_').next()?.parse().ok()?;
            for c in h.a("nodes").iter().filter(|c| c.n("parents.totalCount") < 2) {
                for by in c.a("authors.nodes") {
                    let login = if by.s("user.login").is_empty() { by.s("name") } else { by.s("user.login") };
                    if !known.contains(login) {
                        let f = found.entry((login.into(), by.n("user.databaseId"))).or_insert_with(|| (vec![0; weeks.len()], by.s("avatarUrl").into()));
                        f.0[i] += 1;
                    }
                }
            }
        }
        the_one(&weeks.iter().map(|w| w.1).collect::<Vec<_>>(), found)
    };
    let one = &one;
    std::thread::scope(|s| {
        let asked: Vec<_> = list.iter().enumerate().filter(|(_, p)| p.at("author").is_null()).take(6).map(|(i, p)| (i, s.spawn(move || one(p)))).collect();
        asked.into_iter().filter_map(|(i, t)| Some((i, t.join().ok()??))).collect()
    })
}

type Found = HashMap<(String, i64), (Vec<i64>, String)>;

/// Who made about as many commits in each week, if that is only one.
fn the_one(want: &[i64], found: Found) -> Option<Value> {
    let off = |n: &[i64]| n.iter().zip(want).map(|(a, b)| (a - b).abs()).sum::<i64>();
    let mut all: Vec<_> = found.into_iter().map(|(name, (n, url))| (off(&n), name, url)).collect();
    all.sort();
    let (best, name, url) = all.first()?;
    // (a commit may fall into the week beside)
    let clear = *best * 5 <= want.iter().sum() && all.get(1).is_none_or(|x| x.0 > *best);
    clear.then(|| json!({ "login": name.0, "avatar_url": url }))
}

pub fn contributors(a: &Ask, full: &str) -> Res<Doc> {
    together!(r = info(a, full), v = maybe(a.c.get(&format!("repos/{full}/stats/contributors"))));
    let (r, v) = (r?, v?);
    let mut d = start(&r, full, "Contributors");
    let period = PERIODS.iter().find(|p| p.0 == a.q("period")).unwrap_or(&PERIODS[0]);
    let kinds = [("", "Commits", "c"), ("a", "Additions", "a"), ("d", "Deletions", "d")];
    let kind = kinds.iter().find(|k| k.0 == a.q("type")).unwrap_or(&kinds[0]);
    d.act('p', "Period", Do::Menu(PERIODS.iter().map(|p| act(' ', p.1, Do::Go(a.with("period", p.0)))).collect()));
    d.act('c', "Contributions", Do::Menu(kinds.iter().map(|k| act(' ', k.1, Do::Go(a.with("type", k.0)))).collect()));
    d.line(
        vec![b("Contributors")],
        vec![button(format!("Period: {} {}", period.1, icon::DOWN), "act:p"), t(" "), button(format!("Contributions: {} {}", kind.1, icon::DOWN), "act:c")],
    );
    d.line(vec![t(format!("Contributions per week to {}, excluding merge commits", r.s("default_branch")))], vec![]);
    if counting(&mut d, &v) {
        return Ok(d);
    }
    let mut v = v;
    for (i, who) in nameless(a, full, &v) {
        v[i]["author"] = who;
    }
    let from = now() - period.2 * 86400;
    let inside = |p: &Value| p.a("weeks").iter().filter(|w| w.n("w") >= from).cloned().collect::<Vec<Value>>();
    let people: Vec<(&Value, Vec<Value>)> = v.as_array().into_iter().flatten().map(|p| (p, inside(p))).collect();
    let weeks: Vec<i64> = people.iter().map(|p| &p.1).max_by_key(|w| w.len()).map_or(vec![], |w| w.iter().map(|w| w.n("w")).collect());
    let sum = |w: &[Value], k: &str| w.iter().map(|w| w.n(k)).sum::<i64>();
    let mut people: Vec<_> = people.into_iter().filter(|p| sum(&p.1, "c") > 0).collect();
    people.sort_by_key(|p| std::cmp::Reverse(sum(&p.1, kind.2)));
    let labels: Vec<String> = weeks.iter().map(|w| short(&on(*w))).collect();
    let per: Vec<HashMap<i64, i64>> = people.iter().map(|p| p.1.iter().map(|w| (w.n("w"), w.n(kind.2))).collect()).collect();
    let all: Vec<i64> = weeks.iter().map(|w| per.iter().filter_map(|p| p.get(w)).sum()).collect();
    let word = if kind.2 == "c" { "Contributions" } else { kind.1 };
    d.plain_box();
    d.line(vec![b(format!("{} over time", kind.1))], vec![]);
    if let (Some(first), Some(last)) = (weeks.first(), weeks.last()) {
        d.line(vec![grey(format!("Weekly from {} to {}", on(*first), on(*last)))], vec![]);
    }
    d.free(chart(labels.clone(), Plot::Bars(all), 0, word, 14));
    d.close();
    // everybody in the same measure
    let top = per.iter().flat_map(HashMap::values).copied().max().unwrap_or(0);
    let mut cards = Vec::new();
    for (i, (p, w)) in people.iter().enumerate() {
        let login = p.s("author.login");
        let name = if login.is_empty() { "unknown author" } else { login };
        if !login.is_empty() {
            d.item(Item { go: Some(format!("/{login}")), ..Item::default() });
        }
        let item = (!login.is_empty()).then(|| d.items.len() - 1);
        let row = |left, right| Block::Row { left, right, indent: 0 };
        let counts = vec![
            grey(format!("{} commit{} ", commas(sum(w, "c")), if sum(w, "c") == 1 { "" } else { "s" })),
            c(format!("{}\u{a0}++ ", commas(sum(w, "a"))), GREEN),
            c(format!("{}\u{a0}--", commas(sum(w, "d"))), RED),
        ];
        let counts = Block::Text { spans: counts, indent: 0, hang: 0, bars: 0, mid: false };
        let values = weeks.iter().map(|w| per[i].get(w).copied().unwrap_or(0)).collect();
        cards.push(
            [
                Block::Open { head: false, color: FAINT },
                Block::Side {
                    src: face(p.at("author")),
                    cols: 4,
                    rows: 2,
                    body: vec![row(vec![c(name, BLUE).bold()], vec![count(&format!("#{}", i + 1))]), counts],
                },
                chart(labels.clone(), Plot::Bars(values), top, "", 9),
                Block::Close,
            ]
            .map(|b| (b, item))
            .to_vec(),
        );
    }
    d.free(Block::Cards(cards));
    Ok(d)
}

pub fn commits(a: &Ask, full: &str) -> Res<Doc> {
    together!(r = info(a, full), v = maybe(a.c.get(&format!("repos/{full}/stats/commit_activity"))));
    let (r, v) = (r?, v?);
    let mut d = start(&r, full, "Commits");
    d.name("Commits", vec![]);
    if counting(&mut d, &v) {
        return Ok(d);
    }
    let weeks = v.as_array().cloned().unwrap_or_default();
    let n: Vec<i64> = weeks.iter().map(|w| w.n("total")).collect();
    d.plain_box();
    d.line(vec![b("Commits over time")], vec![grey(format!("{} in the last year", commas(n.iter().sum())))]);
    d.free(chart(weeks.iter().map(|w| short(&on(w.n("week")))).collect(), Plot::Bars(n), 0, "Commits", 14));
    d.close();
    let days: Vec<i64> = (0..7).map(|i| weeks.iter().filter_map(|w| w["days"][i].as_i64()).sum()).collect();
    d.plain_box();
    d.line(vec![b("Commits by day of the week")], vec![]);
    let names = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"].map(str::to_string).to_vec();
    d.free(chart(names, Plot::Bars(days), 0, "Commits", 10));
    d.close();
    Ok(d)
}

pub fn frequency(a: &Ask, full: &str) -> Res<Doc> {
    together!(r = info(a, full), v = maybe(a.c.get(&format!("repos/{full}/stats/code_frequency"))));
    let r = r?;
    let mut d = start(&r, full, "Code frequency");
    d.name("Code frequency", vec![]);
    let v = match v {
        // (more than ten thousand commits: GitHub does not count them)
        Err(Fail::Http(422, m)) => {
            d.say(vec![grey(m)]);
            return Ok(d);
        }
        v => v?,
    };
    if counting(&mut d, &v) {
        return Ok(d);
    }
    let weeks = v.as_array().cloned().unwrap_or_default();
    let n = |k: usize| weeks.iter().map(|w| w[k].as_i64().unwrap_or(0).abs()).collect::<Vec<i64>>();
    d.plain_box();
    d.line(
        vec![b("Additions and deletions per week")],
        vec![c(format!("{} ++  ", commas(n(1).iter().sum())), GREEN), c(format!("{} --", commas(n(2).iter().sum())), RED)],
    );
    d.free(chart(weeks.iter().map(|w| short(&on(w[0].as_i64().unwrap_or(0)))).collect(), Plot::UpDown(n(1), n(2)), 0, "Lines", 18));
    d.close();
    Ok(d)
}

pub fn traffic(a: &Ask, full: &str) -> Res<Doc> {
    let st = |s: &str| maybe(a.c.get(&format!("repos/{full}/traffic/{s}")));
    together!(r = info(a, full), views = st("views"), clones = st("clones"), from = st("popular/referrers"), paths = st("popular/paths"));
    let r = r?;
    let mut d = start(&r, full, "Traffic");
    d.name("Traffic", vec![]);
    let views = views?;
    if views.is_null() {
        d.say(vec![grey("Only those who may push to a repository see its traffic.")]);
        return Ok(d);
    }
    for (v, key, name) in [(clones?, "clones", "Git clones"), (views, "views", "Visitors")] {
        let n = |k: &str| v.a(key).iter().map(|x| x.n(k)).collect::<Vec<i64>>();
        d.plain_box();
        d.line(vec![b(name)], vec![grey("last 14 days")]);
        d.line(
            vec![
                c("● ", UP),
                b(commas(v.n("count"))),
                grey(format!(" {}     ", if key == "clones" { "clones" } else { "views" })),
                c("● ", BAR),
                b(commas(v.n("uniques"))),
                grey(format!(" unique {}", if key == "clones" { "cloners" } else { "visitors" })),
            ],
            vec![],
        );
        let labels = v.a(key).iter().map(|x| short(&date(x.s("timestamp")))).collect();
        d.free(chart(labels, Plot::Lines(vec![(UP, n("count")), (BAR, n("uniques"))]), 0, "", 11));
        d.close();
    }
    for (v, name, key) in [(from?, "Referring sites", "referrer"), (paths?, "Popular content", "path")] {
        d.gap();
        d.open(vec![b(name)], vec![grey(format!("{:>10}{:>18}", "Views", "Unique visitors"))]);
        for x in v.as_array().into_iter().flatten() {
            d.split();
            let n = vec![t(format!("{:>10}{:>18}", commas(x.n("count")), commas(x.n("uniques"))))];
            if key == "path" {
                d.row(x.s("path"), vec![c(x.s("title"), BLUE), grey(format!("  {}", x.s("path")))], n);
            } else {
                d.line(vec![t(x.s(key))], n);
            }
        }
        if v.as_array().is_none_or(Vec::is_empty) {
            d.line(vec![grey("It looks like traffic to this repository is a little light. Check back later.")], vec![]);
        }
        d.close();
    }
    Ok(d)
}

pub fn community(a: &Ask, full: &str) -> Res<Doc> {
    together!(r = info(a, full), v = a.c.get(&format!("repos/{full}/community/profile")));
    let (r, v) = (r?, v?);
    let mut d = start(&r, full, "Community");
    d.name("Community Standards", vec![]);
    d.say(vec![grey("How this project compares to the recommended community standards.")]);
    d.gap();
    let done = v.n("health_percentage").clamp(0, 100) as usize;
    d.line(vec![c("━".repeat(done / 2), GREEN), c("━".repeat(50 - done / 2), FAINT), grey(format!("  {done}%"))], vec![]);
    d.gap();
    d.open(vec![b("Checklist")], vec![]);
    let mut one = |have: bool, name: &str, at: String, file: &str| {
        d.split();
        let left = vec![if have { ic(icon::CHECK, GREEN) } else { ic(icon::DOT, YELLOW) }, t(name)];
        match (at.is_empty(), file.is_empty()) {
            (false, _) => d.row(at, left, vec![]),
            (true, false) if r.b("permissions.push") => {
                d.with(vec![act('\n', "Add", super::repo::new_file_at(full, r.s("default_branch"), file))], left, vec![button("Add", "")]);
            }
            _ => d.line(left, vec![]),
        }
    };
    one(!v.s("description").is_empty(), "Description", String::new(), "");
    for (k, name, file) in [
        ("readme", "README", "README.md"),
        ("code_of_conduct_file", "Code of conduct", "CODE_OF_CONDUCT.md"),
        ("contributing", "Contributing", "CONTRIBUTING.md"),
        ("license", "License", "LICENSE"),
        ("issue_template", "Issue templates", ".github/ISSUE_TEMPLATE/bug_report.md"),
        ("pull_request_template", "Pull request template", ".github/pull_request_template.md"),
    ] {
        let x = &v["files"][k];
        one(!x.is_null(), name, route_of(x.s("html_url")).filter(|r| r != "/").unwrap_or_default(), file);
    }
    d.close();
    Ok(d)
}

pub fn dependencies(a: &Ask, full: &str) -> Res<Doc> {
    together!(r = info(a, full), v = maybe(a.c.get(&format!("repos/{full}/dependency-graph/sbom"))));
    let (r, v) = (r?, v?);
    let mut d = start(&r, full, "Dependency graph");
    d.name("Dependency graph", vec![]);
    let all: Vec<&Value> = v.a("sbom.packages").iter().filter(|p| !p.s("name").contains(full) && !p.s("name").starts_with("com.github.")).collect();
    if v.is_null() {
        d.say(vec![grey("The dependency graph of this repository is off, or you may not see it. It is switched on in the settings under Security.")]);
        return Ok(d);
    }
    d.open(vec![ic(icon::PACKAGE, GREY), b(format!("{} dependencies", commas(all.len() as i64)))], vec![grey("License")]);
    for p in all.iter().take(1000) {
        d.split();
        // `pkg:cargo/image@0.25.1`: who made it known
        let from = p.a("externalRefs").iter().map(|x| x.s("referenceLocator")).find_map(|x| x.strip_prefix("pkg:")?.split('/').next()).unwrap_or("");
        d.line(
            vec![b(p.s("name")), grey(format!("  {}", p.s("versionInfo"))), t("  "), pill(from, GREY)],
            vec![grey(if p.s("licenseConcluded").is_empty() { p.s("licenseDeclared") } else { p.s("licenseConcluded") })],
        );
    }
    if all.is_empty() {
        d.line(vec![grey("No dependencies found.")], vec![]);
    }
    d.close();
    Ok(d)
}

/// The colours of the lines, one after another.
const LANES: [Rgb; 6] = [[88, 166, 255], [63, 185, 80], [210, 153, 34], [163, 113, 247], [248, 81, 73], [57, 197, 207]];

/// The lines that join commits: `lanes` holds what each waits for.
fn joined(lanes: &mut Vec<Option<String>>, id: &str, parents: &[&str]) -> Vec<Span> {
    let me = lanes.iter().position(|l| l.as_deref() == Some(id)).unwrap_or_else(|| {
        let free = lanes.iter().position(Option::is_none).unwrap_or(lanes.len());
        if free == lanes.len() {
            lanes.push(None);
        }
        free
    });
    let mut signs: Vec<char> = lanes.iter().map(|l| if l.is_some() { '│' } else { ' ' }).collect();
    // others that waited for the same end here
    let mut far = me;
    for i in 0..lanes.len() {
        if i != me && lanes[i].as_deref() == Some(id) {
            (lanes[i], signs[i]) = (None, if i > me { '╯' } else { '╰' });
            far = far.max(i);
        }
    }
    lanes[me] = parents.first().map(|p| (*p).to_string());
    for p in parents.iter().skip(1) {
        if lanes.iter().any(|l| l.as_deref() == Some(p)) {
            continue;
        }
        let at = (me + 1..lanes.len()).find(|i| lanes[*i].is_none() && signs[*i] == ' ').unwrap_or(lanes.len());
        if at == lanes.len() {
            lanes.push(None);
            signs.push(' ');
        }
        (lanes[at], signs[at]) = (Some((*p).to_string()), '╮');
        far = far.max(at);
    }
    signs[me] = '●';
    while lanes.last().is_some_and(Option::is_none) {
        lanes.pop();
    }
    let color = |i: usize| LANES[i % LANES.len()];
    let one = |(i, s): (usize, &char)| {
        let through = i >= me && i < far;
        let sign = if through && i > me && *s == ' ' { '─' } else { *s };
        [c(sign.to_string(), if sign == '─' { color(far) } else { color(i) }), c(if through { "─" } else { " " }, color(far))]
    };
    signs.iter().enumerate().flat_map(one).collect()
}

/// The newest first, but no commit before one that is built on it.
fn in_order<'a>(all: &HashMap<&'a str, &'a Value>) -> Vec<&'a Value> {
    let parents = |x: &'a Value| x.a("parents.nodes").iter().map(|p| p.s("oid"));
    let mut children: HashMap<&str, usize> = HashMap::new();
    all.values().flat_map(|x| parents(x)).for_each(|p| *children.entry(p).or_default() += 1);
    let mut ready: std::collections::BinaryHeap<(&str, &str)> =
        all.values().filter(|x| !children.contains_key(x.s("oid"))).map(|x| (x.s("committedDate"), x.s("oid"))).collect();
    let mut out = Vec::with_capacity(all.len());
    while let Some((_, id)) = ready.pop() {
        let x = all[id];
        out.push(x);
        for p in parents(x) {
            let left = children.get_mut(p).expect("counted above");
            *left -= 1;
            if *left == 0
                && let Some(x) = all.get(p)
            {
                ready.push((x.s("committedDate"), p));
            }
        }
    }
    out
}

pub fn network(a: &Ask, full: &str) -> Res<Doc> {
    let part = "...on Commit{history(first:60){nodes{oid messageHeadline committedDate author{name user{login}} parents(first:4){nodes{oid}}}}}";
    let q = format!(
        "query($o:String!,$r:String!){{repository(owner:$o,name:$r){{defaultBranchRef{{name target{{{part}}}}} refs(refPrefix:\"refs/heads/\",first:12,orderBy:{{field:TAG_COMMIT_DATE,direction:DESC}}){{nodes{{name target{{{part}}}}}}}}}}}"
    );
    together!(r = info(a, full), v = a.c.graphql(&q, owner(full)));
    let (r, v) = (r?, v?);
    let mut d = start(&r, full, "Network");
    d.name("Network graph", vec![]);
    d.say(vec![grey("The latest commits of the main branch and of the branches changed last.")]);
    let mut heads: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut all: HashMap<&str, &Value> = HashMap::new();
    // (not further back than what is known of every branch: a line would end nowhere)
    for b in std::iter::once(v.at("repository.defaultBranchRef")).chain(v.a("repository.refs.nodes")) {
        let list = b.a("target.history.nodes");
        if let Some(first) = list.first() {
            let names = heads.entry(first.s("oid")).or_default();
            if !names.contains(&b.s("name")) {
                names.push(b.s("name"));
            }
        }
        all.extend(list.iter().map(|x| (x.s("oid"), x)));
    }
    let list = in_order(&all);
    let mut lanes = Vec::new();
    d.plain_box();
    for x in list.iter().take(200) {
        let parents: Vec<&str> = x.a("parents.nodes").iter().map(|p| p.s("oid")).collect();
        let mut left = joined(&mut lanes, x.s("oid"), &parents);
        left.push(t(" "));
        for n in heads.get(x.s("oid")).into_iter().flatten() {
            left.extend([c(format!(" {n} "), BLUE).on(dim(BLUE)), t(" ")]);
        }
        left.push(t(x.s("messageHeadline").trim()));
        let by = if x.s("author.user.login").is_empty() { x.s("author.name") } else { x.s("author.user.login") };
        d.row(format!("/{full}/commit/{}", x.s("oid")), left, vec![grey(format!("{by}  {}", ago(x.s("committedDate"))))]);
    }
    if list.is_empty() {
        d.line(vec![grey("There are no commits yet.")], vec![]);
    }
    d.close();
    Ok(d)
}

/// `metrics` of the web are for organizations and not in the API: counted here from the latest runs.
pub fn metrics(a: &Ask, full: &str, speed: bool) -> Res<Doc> {
    let run = |n: u8| maybe(a.c.get(&format!("repos/{full}/actions/runs?per_page=100&page={n}")));
    together!(r = info(a, full), one = run(1), two = run(2));
    let at = |s: &str| seconds(s).unwrap_or(0);
    let r = r?;
    let mut d = start(&r, full, if speed { "Actions performance metrics" } else { "Actions usage metrics" });
    d.name(if speed { "Performance metrics" } else { "Usage metrics" }, vec![]);
    let (one, two) = (one?, two.unwrap_or_default());
    let runs: Vec<&Value> = one.a("workflow_runs").iter().chain(two.a("workflow_runs")).collect();
    let mut by: Vec<(&str, i64, Vec<i64>, i64, i64)> = Vec::new();
    for x in &runs {
        let i = by.iter().position(|w| w.1 == x.n("workflow_id")).unwrap_or_else(|| {
            by.push((x.s("name"), x.n("workflow_id"), vec![], 0, 0));
            by.len() - 1
        });
        by[i].4 += 1;
        if x.s("status") == "completed" {
            by[i].2.push((at(x.s("updated_at")) - at(x.s("run_started_at"))).max(0));
            by[i].3 += i64::from(matches!(x.s("conclusion"), "failure" | "timed_out" | "startup_failure"));
        }
    }
    let total: i64 = by.iter().flat_map(|w| &w.2).sum();
    let ended: i64 = by.iter().map(|w| w.2.len() as i64).sum::<i64>().max(1);
    let bad: i64 = by.iter().map(|w| w.3).sum();
    let long = |s: i64| match s {
        s if s < 60 => format!("{s} s"),
        s if s < 3600 => format!("{} m {} s", s / 60, s % 60),
        s => format!("{} h {} m", s / 3600, s % 3600 / 60),
    };
    d.say(vec![grey(format!("Counted from the latest {} runs, by how long each took from start to end.", runs.len()))]);
    d.gap();
    d.plain_box();
    if speed {
        d.line(vec![grey("Average run time  "), b(long(total / ended)), grey("     Failed  "), b(format!("{} %", bad * 100 / ended))], vec![]);
        by.sort_by_key(|w| std::cmp::Reverse(w.2.iter().sum::<i64>() / (w.2.len() as i64).max(1)));
    } else {
        d.line(vec![grey("Total time  "), b(long(total)), grey("     Workflow runs  "), b(commas(runs.len() as i64))], vec![]);
        by.sort_by_key(|w| std::cmp::Reverse(w.2.iter().sum::<i64>()));
    }
    d.close();
    d.gap();
    d.open(
        vec![b("Workflow")],
        vec![grey(if speed { format!("{:>14}{:>10}{:>8}", "Average", "Failed", "Runs") } else { format!("{:>14}{:>8}", "Total time", "Runs") })],
    );
    for (name, id, took, bad, n) in &by {
        d.split();
        let (sum, k) = (took.iter().sum::<i64>(), (took.len() as i64).max(1));
        let right = if speed { format!("{:>14}{:>8} %{n:>8}", long(sum / k), bad * 100 / k) } else { format!("{:>14}{n:>8}", long(sum)) };
        d.row(format!("/{full}/actions/workflows/{id}"), vec![ic(icon::WORKFLOW, GREY), t(*name)], vec![t(right)]);
    }
    if by.is_empty() {
        d.line(vec![grey("There are no workflow runs yet.")], vec![]);
    }
    d.close();
    Ok(d)
}

pub fn pulse(a: &Ask, full: &str) -> Res<Doc> {
    let periods = [("daily", "24 hours", 1), ("halfweekly", "3 days", 3), ("", "1 week", 7), ("monthly", "1 month", 30)];
    let at = a.path.get(3).map_or("", String::as_str);
    let p = periods.iter().find(|p| p.0 == at).unwrap_or(&periods[2]);
    let since = day(p.2);
    let part =
        "{issueCount nodes{...on PullRequest{number title mergedAt createdAt author{login}} ...on Issue{number title createdAt closedAt author{login}}}}";
    let q = format!(
        "query($a:String!,$b:String!,$c:String!,$d:String!){{mp:search(type:ISSUE,first:30,query:$a){part} op:search(type:ISSUE,first:30,query:$b){part} ci:search(type:ISSUE,first:30,query:$c){part} oi:search(type:ISSUE,first:30,query:$d){part}}}"
    );
    let of = |s: &str| format!("repo:{full} {s}:>={since}");
    together!(
        r = info(a, full),
        v = a
            .c
            .graphql(&q, json!({ "a": of("is:pr merged"), "b": of("is:pr is:open created"), "c": of("is:issue closed"), "d": of("is:issue is:open created") })),
    );
    let (r, v) = (r?, v?);
    let mut d = start(&r, full, "Pulse");
    d.act(
        'p',
        "Period",
        Do::Menu(periods.iter().map(|p| act(' ', p.1, Do::Go(format!("/{full}/pulse{}{}", if p.0.is_empty() { "" } else { "/" }, p.0)))).collect()),
    );
    d.name(format!("{} – {}", date(&since), date(&day(0))), vec![button(format!("Period: {} {}", p.1, icon::DOWN), "act:p")]);
    let n = |k: &str| v.n(&format!("{k}.issueCount"));
    // two parts of one line, each in its colour
    let line = |x: i64, y: i64, a: Rgb, z: Rgb| {
        let all = (x + y).max(1);
        let left = (40 * x / all) as usize;
        if x + y == 0 { vec![c("━".repeat(40), FAINT)] } else { vec![c("━".repeat(left), a), c("━".repeat(40 - left), z)] }
    };
    d.open(vec![b("Overview")], vec![]);
    for (x, y, what, zero, one, two) in [
        (n("mp"), n("op"), "active pull requests", (icon::MERGE, PURPLE, "merged"), PURPLE, (icon::PULL, GREEN, "open")),
        (n("ci"), n("oi"), "active issues", (icon::CLOSED, PURPLE, "closed"), PURPLE, (icon::ISSUE, GREEN, "new")),
    ] {
        d.split();
        d.line([vec![b(format!("{:<28}", format!("{} {what}", x + y)))], line(x, y, one, two.1)].concat(), vec![]);
        d.line(vec![ic(zero.0, zero.1), b(commas(x)), grey(format!(" {}     ", zero.2)), ic(two.0, two.1), b(commas(y)), grey(format!(" {}", two.2))], vec![]);
    }
    d.close();
    for (k, what, kind, i, color, when) in [
        ("mp", "Pull requests merged", "pull", icon::MERGE, PURPLE, "mergedAt"),
        ("op", "Pull requests opened", "pull", icon::PULL, GREEN, "createdAt"),
        ("ci", "Issues closed", "issues", icon::CLOSED, PURPLE, "closedAt"),
        ("oi", "Issues opened", "issues", icon::ISSUE, GREEN, "createdAt"),
    ] {
        if n(k) == 0 {
            continue;
        }
        d.gap();
        d.open(vec![b(what), t(" "), count(&many(n(k)))], vec![]);
        for x in v.a(&format!("{k}.nodes")) {
            d.split();
            let mut left = vec![ic(i, color)];
            left.extend(title(x.s("title"), ""));
            left.push(grey(format!("  #{}", x.n("number"))));
            d.row(format!("/{full}/{kind}/{}", x.n("number")), left, vec![grey(format!("{}  {}", x.s("author.login"), ago(x.s(when))))]);
        }
        d.close();
    }
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_is_known_by_its_numbers() {
        let f = |l: &[(&str, &[i64])]| l.iter().map(|(n, w)| (((*n).to_string(), 0), (w.to_vec(), String::new()))).collect();
        let who = |want: &[i64], l| the_one(want, f(l)).map(|v| v.s("login").to_string());
        assert_eq!(who(&[11], &[("Copilot", &[11]), ("x", &[1])]), Some("Copilot".into()));
        assert_eq!(who(&[5, 6], &[("a", &[5, 5]), ("b", &[5, 0])]), Some("a".into()));
        assert_eq!(who(&[1], &[("a", &[1]), ("b", &[1])]), None);
        assert_eq!(who(&[9], &[("a", &[2])]), None);
        assert_eq!(stamp(1_795_305_600 + 3661), "2026-11-22T01:01:01Z");
    }

    #[test]
    fn numbers_and_lines() {
        assert_eq!((commas(4406), commas(12), commas(8_110_144)), ("4,406".into(), "12".into(), "8,110,144".into()));
        let mut lanes = Vec::new();
        let mut row = |id: &str, p: &[&str]| joined(&mut lanes, id, p).iter().map(|s| s.text.as_str()).collect::<String>().trim_end().to_string();
        assert_eq!(row("m", &["a", "x"]), "●─╮");
        assert_eq!(row("x", &["b"]), "│ ●");
        assert_eq!(row("a", &["b"]), "● │");
        assert_eq!(row("b", &["r"]), "●─╯");
        assert_eq!(row("r", &[]), "●");
        assert!(lanes.is_empty());
        // all of one moment: still the children first
        let one = |id: &str, p: &[&str]| json!({ "oid": id, "committedDate": "2026", "parents": { "nodes": p.iter().map(|p| json!({ "oid": p })).collect::<Vec<_>>() } });
        let list = [one("a", &["z"]), one("z", &["b"]), one("b", &["gone"])];
        let all = list.iter().map(|x| (x.s("oid"), x)).collect();
        assert_eq!(in_order(&all).iter().map(|x| x.s("oid")).collect::<String>(), "azb");
    }
}
