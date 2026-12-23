//! A walk over the real GitHub, reading only: every kind of link the pages
//! hold is followed, every action is made into its request, and the requests
//! are written down for tools/check-requests.py. Not part of `cargo test`:
//!
//!     OWN=you/repo ORG=your-org cargo test crawl -- --ignored --nocapture
//!
//! OWN (a repository of yours) and ORG (an organization you are in) are
//! optional: they add the pages only an owner or a member sees.

use crate::doc::*;
use crate::gh::{Client, Fail, find_token};
use crate::pages;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const START: &[&str] = &[
    "/",
    "/notifications",
    "/repositories",
    "/issues",
    "/pulls",
    "/stars",
    "/explore",
    "/gists",
    "/settings",
    "/cli/cli",
    "/cli/cli/discussions",
    "/cli",
    "/cli/cli/issues/15361",
    "/cli/cli/pull/15293",
    "/cli/cli/pull/15293/files",
    "/search?q=terminal",
];

/// The pages to begin with: START and those of OWN and ORG.
fn start(me: &str) -> Vec<String> {
    let mut all: Vec<String> = START.iter().map(|r| (*r).to_string()).collect();
    if let Ok(r) = std::env::var("OWN") {
        all.extend(["", "/issues?q=is%3Aissue", "/pulls?q=is%3Aclosed", "/settings"].map(|p| format!("/{r}{p}")));
    }
    if let Ok(o) = std::env::var("ORG") {
        all.push(format!("/orgs/{o}/teams"));
    }
    all.push(format!("/users/{me}/projects/1"));
    all
}

/// A route with its names and numbers taken out: one kind of page.
fn shape(route: &str, me: &str) -> String {
    let (p, q) = pages::parts(route);
    let repo = p.len() > 1 && !["orgs", "users", "settings", "topics", "trending", "gist", "search", "stars"].contains(&p[0].as_str());
    let mut out: Vec<String> = Vec::new();
    for (i, s) in p.iter().enumerate() {
        let rest = i > 2
            && matches!(p[2].as_str(), "tree" | "blob" | "blame" | "raw" | "commits" | "compare" | "wiki" | "releases" | "labels" | "milestone")
            && !matches!(s.as_str(), "tag" | "new");
        let named = repo && i < 2 || !repo && i == 1 && p[0] != "settings" || p.len() == 1 && !START.contains(&format!("/{s}").as_str());
        if rest {
            out.push("*".into());
            break;
        }
        out.push(if named || s.bytes().all(|b| b.is_ascii_hexdigit()) { "*".into() } else { s.clone() });
    }
    // (own and others' repositories offer other actions)
    let own = p.first().is_some_and(|o| o == me || std::env::var("ORG").is_ok_and(|org| *o == org));
    let mut keys: Vec<String> = q
        .iter()
        .filter(|(k, _)| k.as_str() != "page")
        .map(|(k, v)| if matches!(k.as_str(), "tab" | "type") { format!("{k}={v}") } else { k.clone() })
        .collect();
    keys.sort();
    format!("{own} {}?{}", out.join("/"), keys.join("&"))
}

fn each(acts: &[Act], f: &mut dyn FnMut(&str, &Do)) {
    for a in acts {
        match &a.what {
            Do::Menu(m) => each(m, f),
            w => f(&a.label, w),
        }
    }
}

/// The form filled in, once for every choice it offers.
fn filled(c: &Client, f: &Form, lists: &Mutex<HashMap<String, String>>, bad: &mut Vec<String>) -> Vec<Form> {
    let mut base = f.clone();
    let mut more = Vec::new();
    for (i, x) in f.fields.iter().enumerate() {
        let v = match &x.kind {
            _ if !x.value.is_empty() && !matches!(x.kind, Kind::Pick(_)) => continue,
            Kind::Num => "1".to_string(),
            Kind::Bool => "true".into(),
            Kind::Pick(o) => {
                more.extend(o.iter().map(|o| (i, o.0.clone())));
                continue;
            }
            Kind::Many(o) => o.iter().map(|o| o.0.as_str()).collect::<Vec<_>>().join("\n"),
            Kind::From { path, value, .. } => {
                let known = lists.lock().unwrap().get(path).cloned();
                known.unwrap_or_else(|| {
                    let v = match c.get(path) {
                        Ok(v) => v
                            .get(0)
                            .map(|x| crate::gh::Json::at(x, value).clone())
                            .map_or(String::new(), |x| x.as_str().map_or_else(|| x.to_string(), str::to_string)),
                        Err(e) => {
                            bad.push(format!("list {path}: {e}"));
                            String::new()
                        }
                    };
                    lists.lock().unwrap().insert(path.clone(), v.clone());
                    v
                })
            }
            Kind::Line | Kind::Long => match x.at.as_str() {
                "{from}" => "main".into(),
                "{repo}" => "cli/cli".into(),
                "{number}" => "1".into(),
                "{address}" => "cli/cli#1".into(),
                "{due}" => "2030-01-02".into(),
                "{inputs}" => "a=b".into(),
                "/key" => "ssh-ed25519 AAAA".into(),
                at if at.contains("color") => "ff0000".into(),
                at if at.contains("sha") => "0123456789012345678901234567890123456789".into(),
                _ => "x".into(),
            },
        };
        base.fields[i].value = v;
    }
    let mut out = vec![base.clone()];
    for (i, v) in more {
        let mut f = base.clone();
        f.fields[i].value = v;
        out.push(f);
    }
    out
}

#[test]
#[ignore = "reads the real GitHub"]
fn crawl() {
    let c = {
        let mut c = Client::new(&find_token().expect("signed in"), "https://api.github.com", false);
        c.me = crate::gh::Json::s(&c.get("user").expect("who is signed in"), "login").into();
        c.log = Some(Arc::default());
        c
    };
    let most: usize = std::env::var("PAGES").ok().and_then(|n| n.parse().ok()).unwrap_or(160);
    let todo: Mutex<Vec<(String, String, usize)>> = Mutex::new(start(&c.me).into_iter().rev().map(|r| (r, "start".into(), 0)).collect());
    let shapes: Mutex<HashMap<String, usize>> = Mutex::default();
    let lists: Mutex<HashMap<String, String>> = Mutex::default();
    let out: Mutex<Vec<Value>> = Mutex::default();
    let bad: Mutex<Vec<String>> = Mutex::default();
    let busy = Mutex::new(0usize);
    let done = Mutex::new(0usize);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                loop {
                    let next = {
                        let mut t = todo.lock().unwrap();
                        let n = t.pop();
                        if n.is_some() {
                            *busy.lock().unwrap() += 1;
                        }
                        n
                    };
                    let Some((route, from, depth)) = next else {
                        if *busy.lock().unwrap() == 0 {
                            return;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        continue;
                    };
                    let mut mine = c.clone();
                    mine.log = Some(Arc::default());
                    let mut errors = Vec::new();
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pages::load(&mine, &route, None)));
                    match r {
                        Err(_) => errors.push(format!("PANIC {route}")),
                        Ok(Err(Fail::Http(s, m))) if s == 403 && m.contains("scope") || m.contains("lacks") => println!("scope {route}: {m}"),
                        Ok(Err(e)) => errors.push(format!("{route} (from {from}): {e}")),
                        Ok(Ok(d)) => {
                            let mut go = Vec::new();
                            let mut calls: Vec<(String, Call)> = Vec::new();
                            {
                                let mut see = |label: &str, w: &Do| match w {
                                    Do::Go(t) => go.push(t.clone()),
                                    Do::Call(c) => calls.push((label.into(), c.clone())),
                                    Do::Form(f) if f.goes => {}
                                    Do::Form(f) => {
                                        for f in filled(&mine, f, &lists, &mut errors) {
                                            match crate::send::fill(&f) {
                                                Ok(c) if c.method == "PAGE" => {}
                                                Ok(c) => calls.push((format!("{label} / {}", f.title), c)),
                                                // (nothing to choose from there)
                                                Err(e) if f.fields.iter().any(|x| matches!(x.kind, Kind::From { .. })) => {
                                                    println!("unfilled {route} {label}: {e}")
                                                }
                                                Err(e) => errors.push(format!("{route} {label}: {e}")),
                                            }
                                        }
                                    }
                                    _ => {}
                                };
                                each(&d.acts, &mut see);
                                for i in &d.items {
                                    each(&i.acts, &mut see);
                                }
                            }
                            for a in d.acts.iter().chain(d.items.iter().flat_map(|i| &i.acts)) {
                                if "jkgGoyqNS/.?,[]{}+0123456789".contains(a.key) {
                                    errors.push(format!("{route}: {:?} is taken, for {}", a.key, a.label));
                                }
                            }
                            let double = |acts: &[Act]| {
                                (1..acts.len()).find(|i| acts[*i].key != ' ' && acts[..*i].iter().any(|a| a.key == acts[*i].key)).map(|i| acts[i].label.clone())
                            };
                            for l in std::iter::once(&d.acts).chain(d.items.iter().map(|i| &i.acts)).filter_map(|a| double(a)) {
                                errors.push(format!("{route}: two actions with the key of {l}"));
                            }
                            // a button needs its action, a box its end, and a list to choose from its values
                            let (mut boxes, mut all) = (0i32, String::new());
                            for (b, _) in d.blocks.iter().chain(&d.side) {
                                boxes += i32::from(matches!(b, Block::Open { .. })) - i32::from(matches!(b, Block::Close));
                                all += &format!("{b:?}");
                            }
                            if boxes != 0 {
                                errors.push(format!("{route}: {boxes} boxes stay open"));
                            }
                            for k in all.split("\"act:").skip(1).filter_map(|x| x.chars().next()) {
                                if !d.acts.iter().any(|a| a.key == k) {
                                    errors.push(format!("{route}: a button for {k:?}, which does nothing"));
                                }
                            }
                            for a in &d.acts {
                                if let Do::Choose { path, value, .. } = &a.what
                                    && !lists.lock().unwrap().contains_key(path)
                                {
                                    lists.lock().unwrap().insert(path.clone(), String::new());
                                    match mine.get(path) {
                                        Ok(v) => {
                                            let l = v.as_array().or_else(|| v["tree"].as_array());
                                            if l.is_none_or(|l| l.first().is_some_and(|x| crate::gh::Json::at(x, value).is_null())) {
                                                errors.push(format!("{route}: {} has no {value} in {path}", a.label));
                                            }
                                        }
                                        Err(e) => errors.push(format!("{route}: {}: {path}: {e}", a.label)),
                                    }
                                }
                            }
                            go.extend(d.items.iter().filter_map(|i| i.go.clone()));
                            go.extend(d.tabs.iter().map(|t| t.1.clone()));
                            for t in go {
                                let Some(r) = pages::route_of(&t) else { continue };
                                let r = r.split('#').next().unwrap_or("").to_string();
                                let mut s = shapes.lock().unwrap();
                                let n = s.entry(shape(&r, &c.me)).or_default();
                                if *n < 1 && depth < 4 && s.len() < most {
                                    *s.get_mut(&shape(&r, &c.me)).unwrap() += 1;
                                    todo.lock().unwrap().insert(0, (r, route.clone(), depth + 1));
                                }
                            }
                            // the same request many times over (one a row) is checked once
                            let mut had = std::collections::HashSet::new();
                            for (label, call) in calls {
                                if call.method == "SECRET" || !had.insert((label.clone(), call.method, call.body.to_string().len())) {
                                    continue;
                                }
                                mine.log.as_ref().unwrap().lock().unwrap().clear();
                                match crate::send::send(&mine, &call) {
                                    Ok(_) => out
                                        .lock()
                                        .unwrap()
                                        .extend(mine.log.as_ref().unwrap().lock().unwrap().iter().map(|v| json!({ "page": route, "label": label, "req": v }))),
                                    Err(e) => errors.push(format!("{route} {label} {}: {e}", call.method)),
                                }
                            }
                        }
                    }
                    // the page's own questions
                    out.lock().unwrap().extend(
                        mine.log
                            .as_ref()
                            .unwrap()
                            .lock()
                            .unwrap()
                            .iter()
                            .filter(|v| v["path"] == "graphql")
                            .map(|v| json!({ "page": route, "label": "", "req": v })),
                    );
                    bad.lock().unwrap().extend(errors);
                    *done.lock().unwrap() += 1;
                    *busy.lock().unwrap() -= 1;
                }
            });
        }
    });
    let out = out.into_inner().unwrap();
    let bad = bad.into_inner().unwrap();
    println!("{} pages, {} requests, {} faults", done.into_inner().unwrap(), out.len(), bad.len());
    bad.iter().for_each(|b| println!("BAD {b}"));
    let file = std::env::var("REQUESTS").unwrap_or_else(|_| "target/requests.jsonl".into());
    std::fs::write(file, out.iter().map(|v| format!("{v}\n")).collect::<String>()).unwrap();
}
