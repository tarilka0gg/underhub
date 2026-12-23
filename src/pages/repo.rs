//! A repository: overview, files, commits, branches, people.

use super::*;
use crate::code;
use crate::gh::enc_path;
use crate::md::{Base, markdown};

/// `/repositories`: yours, sorted and filtered.
pub fn mine(a: &Ask) -> Res<Doc> {
    let mut d = Doc::new("Repositories");
    let kind = a.q("type").to_string();
    for (i, k, name) in [
        (icon::REPO, "", "All"),
        (icon::PERSON, "owner", "Owned by me"),
        (icon::GLOBE, "public", "Public"),
        (icon::LOCK, "private", "Private"),
        (icon::CODE, "source", "Sources"),
        (icon::FORK, "fork", "Forks"),
        (icon::ARCHIVE, "archived", "Archived"),
        (icon::PEOPLE, "member", "Contributed to"),
    ] {
        d.nav(i, name, a.with("type", k), k == kind);
    }
    let sort = if a.q("sort").is_empty() { "pushed" } else { a.q("sort") };
    let ask = match kind.as_str() {
        "public" | "private" => format!("visibility={kind}"),
        "" => String::new(),
        "member" => "affiliation=collaborator,organization_member".into(),
        _ => "affiliation=owner".into(),
    };
    let order = if sort == "full_name" { "asc" } else { "desc" };
    let (v, next) = a.c.list(a.next.unwrap_or(&format!("user/repos?per_page=100&sort={sort}&direction={order}&{ask}")))?;
    d.act('n', "New repository", new_form(""));
    d.act(
        'f',
        "Sort",
        Do::Menu(
            [("pushed", "Last pushed"), ("updated", "Last updated"), ("created", "Newest"), ("full_name", "Name")]
                .iter()
                .map(|(k, w)| act(' ', *w, Do::Go(a.with("sort", k))))
                .collect(),
        ),
    );
    if a.next.is_none() {
        d.name(
            "Repositories",
            vec![
                button(format!("{} Find a repository", icon::SEARCH), "act:F"),
                t(" "),
                button(format!("{} Sort {}", icon::SORT, icon::DOWN), "act:f"),
                t(" "),
                green(format!("{} New", icon::REPO), "act:n"),
            ],
        );
    }
    d.act('F', "Find a repository", choose("Repository", "user/repos?sort=pushed&per_page=100", "full_name", "full_name", "/{}"));
    d.before = d.items.len();
    for r in v.as_array().into_iter().flatten() {
        let show = match kind.as_str() {
            "source" => !r.b("fork") && !r.b("archived"),
            "fork" => r.b("fork"),
            "archived" => r.b("archived"),
            _ => true,
        };
        if show {
            repo_row(&mut d, r, r.s("owner.login") == &*a.c.me);
            if r.n("open_issues_count") > 0 {
                d.act_here('i', format!("Issues and pull requests ({})", r.n("open_issues_count")), Do::Go(format!("/{}/issues", r.s("full_name"))));
            }
            d.act_here('c', "Clone", clone(r));
        }
    }
    none(&mut d, "There are no repositories here.");
    d.next = next;
    Ok(d)
}

/// One of a list of GitHub's, found by typing.
pub fn choose(title: &str, path: impl Into<String>, value: &'static str, words: &'static str, to: impl Into<String>) -> Do {
    Do::Choose { title: title.into(), path: path.into(), value, words, to: to.into() }
}

fn clone(r: &Value) -> Do {
    Do::Clone { url: r.s("ssh_url").into(), name: r.s("name").into() }
}

pub fn new_form(org: &str) -> Do {
    let path = if org.is_empty() { "user/repos".to_string() } else { format!("orgs/{org}/repos") };
    form(
        "New repository",
        vec![
            field("/name", "Name", Kind::Line).must(),
            field("/description", "Description", Kind::Line),
            field("/private", "Private", Kind::Bool).is("true"),
            field("/auto_init", "Start with a README", Kind::Bool).is("false"),
            field("/gitignore_template", "gitignore for (Rust, C, Go…)", Kind::Line),
            field(
                "/license_template",
                "Licence",
                pick(&[
                    ("", "none"),
                    ("mit", "MIT"),
                    ("gpl-3.0", "GPL 3"),
                    ("gpl-2.0", "GPL 2"),
                    ("apache-2.0", "Apache 2"),
                    ("agpl-3.0", "AGPL 3"),
                    ("bsd-3-clause", "BSD 3-clause"),
                    ("mpl-2.0", "MPL 2"),
                    ("unlicense", "Unlicense"),
                ]),
            ),
        ],
        call("POST", path, json!({}), "created").then(Then::GoTo("full_name")),
    )
}

pub fn new(_: &Ask, org: &str) -> Res<Doc> {
    let mut d = Doc::new("New repository");
    d.with(vec![act('\n', "Create", new_form(org))], vec![green("Create a new repository", "")], vec![]);
    Ok(d)
}

/// What every page of a repository has: its name, tabs and common actions.
pub fn frame(d: &mut Doc, r: &Value, tab: &str) {
    let full = r.s("full_name").to_string();
    d.title = format!("{full}{}", if tab.is_empty() || tab == "Code" { String::new() } else { format!(" · {tab}") });
    let at = |s: &str| format!("/{full}{s}");
    let n = |k: &str| {
        let n = r.n(&format!("counts.{k}.totalCount"));
        if n > 0 { many(n) } else { String::new() }
    };
    let mut tabs = vec![("Code", at(""), String::new())];
    if r.b("has_issues") || !r.at("has_issues").is_boolean() {
        tabs.push(("Issues", at("/issues"), n("issues")));
    }
    tabs.push(("Pull requests", at("/pulls"), n("pullRequests")));
    if r.b("has_discussions") {
        tabs.push(("Discussions", at("/discussions"), n("discussions")));
    }
    tabs.push(("Actions", at("/actions"), String::new()));
    if r.b("has_projects") {
        tabs.push(("Projects", at("/projects"), String::new()));
    }
    if r.b("has_wiki") {
        tabs.push(("Wiki", at("/wiki"), String::new()));
    }
    tabs.push(("Security", at("/security"), String::new()));
    tabs.push(("Insights", at("/pulse"), String::new()));
    if r.b("permissions.admin") {
        tabs.push(("Settings", at("/settings"), String::new()));
    }
    for (name, to, count) in tabs {
        d.tab(name, to, count, name == tab);
    }
}

const COUNTS: &str = "query($o:String!,$r:String!){repository(owner:$o,name:$r){issues(states:OPEN){totalCount} pullRequests(states:OPEN){totalCount} discussions{totalCount} releases{totalCount} refs(refPrefix:\"refs/heads/\"){totalCount} tags:refs(refPrefix:\"refs/tags/\"){totalCount} latestRelease{name tagName publishedAt} codeOfConduct{name} contributingGuidelines{url} isSecurityPolicyEnabled deployments{totalCount}}}";

/// The repository as pages need it: its rights, features and counts.
pub fn info(a: &Ask, full: &str) -> Res<Value> {
    together!(r = a.c.soft(&format!("repos/{full}")), n = a.c.soft_graphql(COUNTS, owner(full)));
    let mut r = r?;
    if let (Some(o), Ok(n)) = (r.as_object_mut(), n) {
        o.insert("counts".into(), n.at("repository").clone());
    }
    Ok(r)
}

pub fn page(a: &Ask, full: &str, rest: &[&str]) -> Res<Doc> {
    match rest {
        [] => overview(a, full, ""),
        ["tree", branch] => overview(a, full, branch),
        ["tree", ..] => tree(a, full, &rest[1..]),
        ["blob", ..] => blob(a, full, &rest[1..]),
        ["blame", ..] => blame(a, full, &rest[1..]),
        ["raw", ..] => blob(a, full, &rest[1..]),
        ["commits"] => commits(a, full, &[]),
        ["commits", at @ ..] => commits(a, full, at),
        ["commit", sha, ..] => commit(a, full, sha),
        ["compare", ..] => compare(a, full, &rest[1..].join("/")),
        ["branches", ..] => branches(a, full),
        ["tags"] => tags(a, full),
        ["stargazers", ..] => people_of(a, full, "stargazers", "Stargazers"),
        ["watchers"] => people_of(a, full, "subscribers", "Watchers"),
        ["forks", ..] | ["network", "members"] => forks(a, full),
        ["network", "dependencies" | "dependents"] => insights::dependencies(a, full),
        ["network", ..] => insights::network(a, full),
        ["graphs", "contributors"] | ["contributors"] => insights::contributors(a, full),
        ["graphs", "traffic"] => insights::traffic(a, full),
        ["graphs", "commit-activity"] => insights::commits(a, full),
        ["graphs", "code-frequency"] => insights::frequency(a, full),
        ["community"] => insights::community(a, full),
        ["pulse" | "graphs" | "insights", ..] => insights::pulse(a, full),
        ["actions", "metrics", what] => insights::metrics(a, full, *what == "performance"),
        ["activity"] => activity(a, full),
        ["wiki", ..] => wiki(a, full),
        ["find", ..] => overview(a, full, ""),
        ["issues", "new", ..] => talk::new_issue(a, full),
        ["issues", n, ..] if n.bytes().all(|b| b.is_ascii_digit()) => talk::issue(a, full, n),
        ["issues", ..] => talk::list(a, full, "issue"),
        ["pulls", ..] => talk::list(a, full, "pr"),
        ["pull", n, ..] => talk::pull(a, full, n, rest.get(2).copied().unwrap_or("")),
        ["labels", name] => talk::labelled(a, full, name),
        ["labels"] => talk::labels(a, full),
        ["milestones"] => talk::milestones(a, full),
        ["milestone", n] => talk::milestone(a, full, n),
        ["discussions", n] if n.bytes().all(|b| b.is_ascii_digit()) => talk::discussion(a, full, n),
        ["discussions", ..] => talk::discussions(a, full),
        ["projects", ..] => talk::repo_projects(a, full),
        ["actions", "runs", id, "job", job, ..] => actions::log(a, full, id, job),
        ["actions", "runs", id, ..] => actions::run(a, full, id),
        ["actions", "workflows", file, ..] => actions::runs(a, full, file),
        ["actions", "caches"] => actions::caches(a, full),
        ["actions", ..] => actions::runs(a, full, ""),
        ["releases", "tag", tag @ ..] => actions::release(a, full, &tag.join("/")),
        ["releases", "latest"] => actions::release(a, full, ""),
        ["releases", ..] => actions::releases(a, full),
        ["deployments", ..] => actions::deployments(a, full),
        ["packages" | "pkgs", ..] => actions::packages(a, full.split('/').next().unwrap_or("")),
        ["security", ..] => admin::security(a, full, rest.get(1).copied().unwrap_or("")),
        ["settings", ..] => admin::settings(a, full, &rest[1..]),
        ["fork"] => overview(a, full, ""),
        ["community", "code-of-conduct"] => {
            let v = a.c.graphql("query($o:String!,$r:String!){repository(owner:$o,name:$r){codeOfConduct{name body}}}", owner(full))?;
            let mut d = Doc::new("");
            frame(&mut d, &info(a, full)?, "Code");
            d.name(v.s("repository.codeOfConduct.name"), vec![]);
            markdown(&mut d, v.s("repository.codeOfConduct.body"), &Base { repo: full.into(), branch: "HEAD".into(), ..Base::default() }, None);
            Ok(d)
        }
        _ => Ok(elsewhere(a.route)),
    }
}

/// A branch may have slashes: the longest name that is one, then the path.
fn split(a: &Ask, full: &str, at: &[&str]) -> (String, String) {
    let first = at.first().copied().unwrap_or("HEAD").to_string();
    let rest = |n: usize| at.get(n..).unwrap_or(&[]).join("/");
    if at.len() < 2 || first == "HEAD" || first.len() == 40 {
        return (first, rest(1));
    }
    let v = a.c.soft(&format!("repos/{full}/git/matching-refs/heads/{}", enc(&first))).unwrap_or_default();
    let all = at.join("/");
    let best = v
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| r.s("ref").trim_start_matches("refs/heads/"))
        .filter(|b| all == *b || all.starts_with(&format!("{b}/")))
        .max_by_key(|b| b.len());
    match best {
        Some(b) => (b.to_string(), all[b.len()..].trim_start_matches('/').to_string()),
        None => (first, rest(1)),
    }
}

/// Things to do with a repository, wherever its files are shown.
fn repo_acts(d: &mut Doc, r: &Value, starred: bool, watch: &Value, branch: &str) {
    let full = r.s("full_name").to_string();
    let push = r.b("permissions.push");
    if starred {
        d.act('s', "Unstar", Do::Call(call("DELETE", format!("user/starred/{full}"), Value::Null, "unstarred")));
    } else {
        d.act('s', "Star", Do::Call(call("PUT", format!("user/starred/{full}"), Value::Null, format!("starred {full}"))));
    }
    let sub = format!("repos/{full}/subscription");
    d.act(
        'w',
        if watch.b("subscribed") {
            "Unwatch"
        } else if watch.b("ignored") {
            "Stop ignoring"
        } else {
            "Watch"
        },
        Do::Menu(vec![
            act('a', "All activity", Do::Call(call("PUT", sub.clone(), json!({ "subscribed": true, "ignored": false }), "watching all activity"))),
            act('p', "Participating and @mentions", Do::Call(call("DELETE", sub.clone(), Value::Null, "participating and @mentions"))),
            act('i', "Ignore", Do::Call(call("PUT", sub, json!({ "subscribed": false, "ignored": true }), "ignored"))),
        ]),
    );
    let https = format!("https://github.com/{full}.git");
    d.act(
        'c',
        "Code",
        Do::Menu(vec![
            act('c', "Clone to this computer", clone(r)),
            act('h', format!("{} Copy HTTPS: {https}", icon::COPY), Do::Copy(https.clone())),
            act('s', format!("{} Copy SSH: {}", icon::COPY, r.s("ssh_url")), Do::Copy(r.s("ssh_url").into())),
            act('g', format!("{} Copy GitHub CLI: gh repo clone {full}", icon::COPY), Do::Copy(format!("gh repo clone {full}"))),
            act(
                'z',
                "Download ZIP",
                Do::Download { path: format!("repos/{full}/zipball/{}", enc_path(branch)), name: format!("{}-{}.zip", r.s("name"), branch.replace('/', "-")) },
            ),
            act(
                't',
                "Download tar.gz",
                Do::Download {
                    path: format!("repos/{full}/tarball/{}", enc_path(branch)),
                    name: format!("{}-{}.tar.gz", r.s("name"), branch.replace('/', "-")),
                },
            ),
        ]),
    );
    d.act(
        'F',
        "Fork",
        form(
            format!("Fork {full}"),
            vec![
                field("/name", "Name", Kind::Line).is(r.s("name")),
                field("/organization", "In the organization (empty: yours)", Kind::Line),
                field("/default_branch_only", "Default branch only", Kind::Bool).is("true"),
            ],
            call("POST", format!("repos/{full}/forks"), json!({}), "forked").then(Then::GoTo("full_name")),
        ),
    );
    if r.b("fork") && push {
        d.act('Y', "Sync fork", Do::Call(call("POST", format!("repos/{full}/merge-upstream"), json!({ "branch": branch }), "up to date")));
    }
    d.act('b', "Switch branches", choose("Branch", format!("repos/{full}/branches?per_page=100"), "name", "name", format!("/{full}/tree/{{}}")));
    d.act(
        't',
        "Go to file",
        choose("Go to file", format!("repos/{full}/git/trees/{}?recursive=1", enc(branch)), "path", "path", format!("/{full}/blob/{}/{{}}", enc_path(branch))),
    );
    d.act('B', "All branches", Do::Go(format!("/{full}/branches")));
    d.act('T', "Tags", Do::Go(format!("/{full}/tags")));
    d.act('h', "Commits", Do::Go(format!("/{full}/commits/{}", enc_path(branch))));
    d.act(
        'f',
        "Search this repository",
        Do::Form(Form {
            title: format!("Search in {full}"),
            fields: vec![
                field("q", "Words", Kind::Line).is(format!("repo:{full} ")).must(),
                field(
                    "type",
                    "Kind",
                    pick(&[("code", "code"), ("issues", "issues"), ("pullrequests", "pull requests"), ("commits", "commits"), ("discussions", "discussions")]),
                )
                .is("code"),
            ],
            call: call("GET", "/search", Value::Null, ""),
            edit: None,
            goes: true,
        }),
    );
    if push {
        d.act(
            'n',
            "Add file",
            Do::Menu(vec![
                act('f', "Create new file", new_file(&full, branch, "")),
                act('u', "Upload a file", Do::Upload { path: format!("repos/{full}/contents/"), repo_file: true, branch: branch.into() }),
                act('b', "New branch", new_branch(&full, branch)),
                act('i', "New issue", Do::Go(format!("/{full}/issues/new"))),
                act('p', "New pull request", talk::new_pull(&full, r.s("default_branch"), branch)),
                act('r', "New release", actions::release_form(&full, &Value::Null)),
            ]),
        );
    } else {
        d.act('n', "New issue", Do::Go(format!("/{full}/issues/new")));
    }
}

pub fn new_branch(full: &str, from: &str) -> Do {
    form(
        "New branch",
        vec![field("/variables/i/name", "Name", Kind::Line).must(), field("{from}", "From (branch, tag or commit)", Kind::Line).is(from).must()],
        // (made in two steps: the commit is looked up first)
        call("BRANCH", format!("repos/{full}"), json!({}), "branch made").then(Then::Go(format!("/{full}/branches"))),
    )
}

fn new_file(full: &str, branch: &str, dir: &str) -> Do {
    new_file_at(full, branch, &if dir.is_empty() { String::new() } else { format!("{}/", dir.trim_end_matches('/')) })
}

pub fn new_file_at(full: &str, branch: &str, path: &str) -> Do {
    form(
        format!("New file in {full}"),
        vec![
            field("{path}", "Path", Kind::Line).is(path).must(),
            field("/content", "Content (ctrl-e: editor)", Kind::Long).b64().is(""),
            field("/message", "Commit message", Kind::Line).is("Add a file").must(),
            field("/branch", "Branch", Kind::Line).is(branch),
        ],
        call("PUT", format!("repos/{full}/contents/{{path}}"), json!({}), "committed"),
    )
}

/// The last commit of each file, 40 of them in a question.
fn last_commits(a: &Ask, full: &str, branch: &str, files: &Value) -> std::collections::HashMap<String, Value> {
    let paths: Vec<&str> = files.as_array().into_iter().flatten().map(|f| f.s("path")).take(160).collect();
    let mut out = std::collections::HashMap::new();
    let answers: Vec<Value> = std::thread::scope(|s| {
        let all: Vec<_> = paths
            .chunks(40)
            .map(|some| {
                s.spawn(move || {
                    let ask: String = some
                        .iter()
                        .enumerate()
                        .map(|(i, p)| format!("f{i}:history(first:1,path:{}){{nodes{{oid messageHeadline committedDate}}}} ", json!(p)))
                        .collect();
                    let mut vars = owner(full);
                    vars["e"] = json!(branch);
                    a.c.graphql(
                        &format!("query($o:String!,$r:String!,$e:String!){{repository(owner:$o,name:$r){{object(expression:$e){{...on Commit{{{ask}}}}}}}}}"),
                        vars,
                    )
                    .unwrap_or_default()
                })
            })
            .collect();
        all.into_iter().map(|h| h.join().unwrap_or_default()).collect()
    });
    for (some, v) in paths.chunks(40).zip(answers) {
        for (i, p) in some.iter().enumerate() {
            out.insert((*p).to_string(), v.at(&format!("repository.object.f{i}.nodes.0")).clone());
        }
    }
    out
}

fn overview(a: &Ask, full: &str, branch: &str) -> Res<Doc> {
    let c_ = a.c;
    let at = if branch.is_empty() { String::new() } else { format!("?ref={}", enc(branch)) };
    let sha = if branch.is_empty() { String::new() } else { format!("&sha={}", enc(branch)) };
    let mut vars = owner(full);
    vars["e"] = json!(if branch.is_empty() { "HEAD" } else { branch });
    together!(
        r = info(a, full),
        files = {
            let f = maybe(c_.get(&format!("repos/{full}/contents/{at}")));
            let l = f.as_ref().map(|f| last_commits(a, full, if branch.is_empty() { "HEAD" } else { branch }, f)).unwrap_or_default();
            f.map(|f| (f, l))
        },
        readme = c_.soon(maybe(c_.get(&format!("repos/{full}/readme{at}")))),
        html = c_.raw(&format!("repos/{full}/readme{at}"), "application/vnd.github.html+json").or(Ok(vec![])),
        last = maybe(c_.get(&format!("repos/{full}/commits?per_page=1{sha}"))),
        langs = maybe(c_.get(&format!("repos/{full}/languages"))),
        starred = Ok(c_.is(&format!("user/starred/{full}"))),
        watch = maybe(c_.get(&format!("repos/{full}/subscription"))),
        people = maybe(c_.get(&format!("repos/{full}/contributors?per_page=12"))),
        state = c_.graphql("query($o:String!,$r:String!,$e:String!){repository(owner:$o,name:$r){object(expression:$e){...on Commit{history{totalCount} statusCheckRollup{state}}}}}", vars),
    );
    let r = r?;
    let full = r.s("full_name").to_string(); // (a renamed one answers with its new name)
    let mut d = Doc::new("");
    frame(&mut d, &r, "Code");
    let state = state.unwrap_or_default();
    let state = state.at("repository.object");
    let main = r.s("default_branch").to_string();
    let branch = if branch.is_empty() { main.clone() } else { branch.to_string() };
    let (starred, watch) = (starred?, watch.unwrap_or_default());
    repo_acts(&mut d, &r, starred, &watch, &branch);
    let counts = r.at("counts");
    let of = |k: &str| counts.n(&format!("{k}.totalCount"));
    let down = icon::DOWN;

    // its name and what one does with it
    let mut name = vec![mug(&face(r.at("owner")), format!("/{}", r.s("owner.login"))), t("  "), b(r.s("name")), t("  ")];
    name.push(pill(if r.b("private") { "Private" } else { "Public" }, GREY));
    for (on, word, color) in [(r.b("archived"), "Archived", YELLOW), (r.b("is_template"), "Template", GREY)] {
        if on {
            name.extend([t(" "), pill(word, color)]);
        }
    }
    let watching = watch.b("subscribed");
    let buttons = vec![
        button(format!("{} {} {} {down}", icon::EYE, if watching { "Unwatch" } else { "Watch" }, many(r.n("subscribers_count"))), "act:w"),
        t(" "),
        button(format!("{} Fork {}", icon::FORK, many(r.n("forks_count"))), "act:F"),
        t(" "),
        button(
            format!("{} {} {}", if starred { icon::STARRED } else { icon::STAR }, if starred { "Starred" } else { "Star" }, many(r.n("stargazers_count"))),
            "act:s",
        ),
    ];
    d.line(name, buttons);
    if r.b("fork") {
        d.line(vec![grey("forked from "), c(r.s("parent.full_name"), BLUE).to(format!("/{}", r.s("parent.full_name")))], vec![]);
    }
    d.free(Block::Rule);

    // the toolbar over the files
    let mut right = vec![button(format!("{} Go to file  t", icon::SEARCH), "act:t"), t(" ")];
    if r.b("permissions.push") {
        right.extend([button(format!("Add file {down}"), "act:n"), t(" ")]);
    }
    right.push(green(format!("{} Code {down}", icon::CODE), "act:c"));
    d.line(
        vec![
            button(format!("{} {branch} {down}", icon::BRANCH), "act:b"),
            t("  "),
            ic(icon::BRANCH, GREY),
            b(many(of("refs"))).to(format!("/{full}/branches")),
            grey(" Branches  ").to(format!("/{full}/branches")),
            ic(icon::TAG, GREY),
            b(many(of("tags"))).to(format!("/{full}/tags")),
            grey(" Tags").to(format!("/{full}/tags")),
        ],
        right,
    );
    d.gap();
    if r.b("fork") && branch == main {
        d.line(vec![grey(format!("This branch may be behind {}.", r.s("parent.full_name")))], vec![button(format!("{} Sync fork", icon::SYNC), "act:Y")]);
        d.gap();
    }

    // files
    let (files, lasts) = files?;
    let head = last.unwrap_or_default();
    let head = head.at("0");
    if head.is_null() {
        d.open(vec![b("This repository is empty")], vec![]);
        for l in [
            "git init",
            "git add .",
            "git commit -m \"first commit\"",
            &format!("git remote add origin {}", r.s("ssh_url")),
            &format!("git push -u origin {branch}"),
        ] {
            d.line(vec![t(l)], vec![]);
        }
    } else {
        let (mut left, mut right) = last_commit(head, &full);
        left.push(talk::rollup(state.s("statusCheckRollup.state")));
        let to = format!("/{full}/commits/{}", enc_path(&branch));
        right.extend([t("   "), ic(icon::HISTORY, GREY), b(format!("{} Commits", many(state.n("history.totalCount")))).to(to)]);
        d.open(left, right);
        file_rows(&mut d, &files, &lasts, &full, &branch);
    }
    d.close();
    let (readme, html) = (readme?, html?);
    let licence = r.s("license.spdx_id");
    let lic_name = if licence.is_empty() || licence == "NOASSERTION" { String::new() } else { format!("{licence} license") };
    let lic_to = files.as_array().into_iter().flatten().find(|f| {
        let n = f.s("name").to_ascii_lowercase();
        n.starts_with("licen") || n.starts_with("copying")
    });
    let lic_to = lic_to.map(|f| format!("/{full}/blob/{}/{}", enc_path(&branch), enc_path(f.s("path"))));
    if !readme.is_null() {
        d.gap();
        let mut left = vec![ic(icon::BOOK, GREY), b("README")];
        if let (false, Some(to)) = (lic_name.is_empty(), &lic_to) {
            left.extend([t("   "), ic(icon::LAW, GREY), grey(lic_name.clone()).to(to.clone())]);
        }
        d.open(
            left,
            if r.b("permissions.push") {
                vec![ic(icon::PENCIL, GREY).to(format!("/{full}/blob/{}/{}", enc_path(&branch), enc_path(readme.s("path"))))]
            } else {
                vec![]
            },
        );
        let text = decode(readme.s("content"));
        let dir = readme.s("path").rsplit_once('/').map_or("", |p| p.0);
        let base = Base { repo: full.clone(), branch: branch.clone(), dir: dir.into(), html: String::from_utf8_lossy(&html).into_owned() };
        show_text(&mut d, readme.s("name"), &text, &base);
        d.close();
    }

    // About, beside them
    d.aside = true;
    d.part("About", if r.b("permissions.admin") { vec![ic(icon::GEAR, GREY).to(format!("/{full}/settings"))] } else { vec![] });
    d.gap();
    d.say(vec![if r.s("description").is_empty() { grey("No description, website, or topics provided.") } else { t(r.s("description")) }]);
    if !r.s("homepage").is_empty() {
        d.gap();
        d.row(r.s("homepage"), vec![ic(icon::LINK, GREY), c(r.s("homepage").trim_start_matches("https://").trim_end_matches('/'), BLUE).bold()], vec![]);
    }
    if !r.a("topics").is_empty() {
        let topics = || r.a("topics").iter().filter_map(Value::as_str);
        let menu = topics().map(|x| act(' ', x, Do::Go(format!("/topics/{x}")))).collect();
        d.gap();
        d.item(Item { acts: vec![act('\n', "Topics", Do::Menu(menu))], ..Item::default() });
        let spans = topics().flat_map(|x| [c(format!(" {x} "), BLUE).on(dim(BLUE)).to(format!("/topics/{x}")), t(" ")]).collect();
        d.put(Block::Text { spans, indent: 0, hang: 0, bars: 0, mid: false });
    }
    d.gap();
    if let (false, Some(to)) = (lic_name.is_empty(), lic_to) {
        d.row(to, vec![ic(icon::LAW, GREY), grey(lic_name)], vec![]);
    }
    if !counts.s("codeOfConduct.name").is_empty() {
        d.row(format!("/{full}/community/code-of-conduct"), vec![ic(icon::CONDUCT, GREY), grey("Code of conduct")], vec![]);
    }
    if let Some(to) = route_of(counts.s("contributingGuidelines.url")).filter(|t| t.len() > 1) {
        d.row(to, vec![ic(icon::PEOPLE, GREY), grey("Contributing")], vec![]);
    }
    if counts.b("isSecurityPolicyEnabled") {
        d.row(format!("/{full}/security/policy"), vec![ic(icon::LAW, GREY), grey("Security policy")], vec![]);
    }
    d.row(format!("/{full}/activity"), vec![ic(icon::PULSE, GREY), grey("Activity")], vec![]);
    for (to, i, n, word) in [
        ("stargazers", icon::STAR, r.n("stargazers_count"), "stars"),
        ("watchers", icon::EYE, r.n("subscribers_count"), "watching"),
        ("forks", icon::FORK, r.n("forks_count"), "forks"),
    ] {
        d.row(format!("/{full}/{to}"), vec![ic(i, GREY), b(many(n)), grey(format!(" {word}"))], vec![]);
    }
    let rel = counts.at("latestRelease");
    d.part("Releases", vec![count(&many(of("releases")))]);
    if rel.is_null() {
        let to = format!("/{full}/releases");
        d.row(to, vec![grey(if of("tags") > 0 { format!("{} tags", of("tags")) } else { "No releases published".into() })], vec![]);
    } else {
        let name = if rel.s("name").is_empty() { rel.s("tagName") } else { rel.s("name") };
        d.row(format!("/{full}/releases/tag/{}", enc(rel.s("tagName"))), vec![ic(icon::TAG, GREEN), b(name)], vec![pill("Latest", GREEN)]);
        d.sub(vec![grey(ago(rel.s("publishedAt")))]);
        if of("releases") > 1 {
            d.row(format!("/{full}/releases"), vec![c(format!("+ {} releases", of("releases") - 1), BLUE)], vec![]);
        }
    }
    let people = people.unwrap_or_default();
    if people.as_array().is_some_and(|p| p.len() > 1) {
        d.part("Contributors", vec![]);
        d.gap();
        let menu = people.as_array().into_iter().flatten().map(|u| act(' ', u.s("login"), Do::Go(format!("/{}", u.s("login"))))).collect();
        d.item(Item { acts: vec![act('\n', "Contributors", Do::Menu(menu))], ..Item::default() });
        let spans = people.as_array().into_iter().flatten().flat_map(|u| [mug(&face(u), format!("/{}", u.s("login"))), t(" ")]).collect();
        d.put(Block::Row { left: spans, right: vec![], indent: 0 });
        d.row(format!("/{full}/graphs/contributors"), vec![c("All contributors", BLUE)], vec![]);
    }
    if of("deployments") > 0 {
        d.part("Deployments", vec![count(&many(of("deployments")))]);
        d.row(format!("/{full}/deployments"), vec![ic(icon::ROCKET, GREEN), c("Show deployments", BLUE)], vec![]);
    }
    if let Some(l) = langs.unwrap_or_default().as_object().filter(|l| !l.is_empty()) {
        d.part("Languages", vec![]);
        d.gap();
        let sum = l.values().filter_map(Value::as_i64).sum::<i64>().max(1) as f64;
        let mut bar = Vec::new();
        let mut names = Vec::new();
        for (k, v) in l.iter().take(8) {
            let share = v.as_i64().unwrap_or(0) as f64 / sum;
            bar.push(c("━".repeat((share * 36.0).round() as usize), lang_color(k)));
            if share >= 0.001 {
                names.extend([c("●\u{a0}", lang_color(k)), b(k.replace(' ', "\u{a0}")), grey(format!("\u{a0}{:.1}%   ", share * 100.0))]);
            }
        }
        d.free(Block::Row { left: bar, right: vec![], indent: 0 });
        d.free(Block::Text { spans: names, indent: 0, hang: 0, bars: 0, mid: false });
    }
    d.aside = false;
    Ok(d)
}

pub fn owner(full: &str) -> Value {
    let (o, r) = full.split_once('/').unwrap_or((full, ""));
    json!({ "o": o, "r": r })
}

pub fn decode(b64: &str) -> String {
    use base64::Engine as _;
    let clean: String = b64.chars().filter(|c| !c.is_whitespace()).collect();
    String::from_utf8_lossy(&base64::engine::general_purpose::STANDARD.decode(clean).unwrap_or_default()).into_owned()
}

fn show_text(d: &mut Doc, name: &str, text: &str, base: &Base) {
    let low = name.to_ascii_lowercase();
    if low.ends_with(".md") || low.ends_with(".markdown") || low.ends_with(".mdx") {
        markdown(d, text, base, None);
    } else {
        for l in code::highlight("", text) {
            d.free(Block::Raw { gutter: vec![], spans: l, bg: None, indent: 0 });
        }
    }
}

type Lasts = std::collections::HashMap<String, Value>;

fn file_rows(d: &mut Doc, files: &Value, last: &Lasts, full: &str, branch: &str) {
    let mut f: Vec<&Value> = files.as_array().into_iter().flatten().collect();
    f.sort_by_key(|v| (v.s("type") != "dir", v.s("name").to_lowercase()));
    for v in f {
        let (name, path) = (v.s("name"), v.s("path"));
        let (i, color, kind) = match v.s("type") {
            "dir" => (icon::DIR, [145, 152, 161], "tree"),
            "symlink" => (icon::SYMLINK, GREY, "blob"),
            "submodule" => (icon::SUBMODULE, GREY, "tree"),
            _ => (icon::FILE, GREY, "blob"),
        };
        let go = if v.s("type") == "submodule" || !v.s("submodule_git_url").is_empty() {
            route_of(v.s("html_url")).unwrap_or_default()
        } else {
            format!("/{full}/{kind}/{}/{}", enc_path(branch), enc_path(path))
        };
        let x = last.get(path).unwrap_or(&Value::Null);
        d.item(Item { go: Some(go), ..Item::default() });
        d.put(Block::Cells {
            a: vec![ic(i, color), t(name)],
            b: vec![grey(x.s("messageHeadline").trim()).to(format!("/{full}/commit/{}", x.s("oid")))],
            right: vec![grey(ago(x.s("committedDate")))],
            share: 32,
        });
        d.act_here('H', "History", Do::Go(format!("/{full}/commits/{}/{}", enc_path(branch), enc_path(path))));
    }
}

/// The path as links to each folder.
fn crumbs(d: &mut Doc, full: &str, branch: &str, path: &str) {
    let mut spans = vec![
        button(format!("{} {branch} {}", icon::BRANCH, icon::DOWN), "act:b"),
        t("  "),
        c(full.split('/').next_back().unwrap_or(""), BLUE).to(format!("/{full}/tree/{}", enc_path(branch))),
    ];
    let mut menu = vec![act(' ', "/", Do::Go(format!("/{full}/tree/{}", enc_path(branch))))];
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    for (i, p) in parts.iter().enumerate() {
        spans.push(grey(" / "));
        if i + 1 == parts.len() {
            spans.push(b(*p));
        } else {
            let to = format!("/{full}/tree/{}/{}", enc_path(branch), enc_path(&parts[..=i].join("/")));
            spans.push(c(*p, BLUE).to(to.clone()));
            menu.push(act(' ', format!("{p}/"), Do::Go(to)));
        }
    }
    menu.reverse();
    d.item(Item { acts: vec![act('\n', "Folders", Do::Menu(menu))], ..Item::default() });
    d.put(Block::Row { left: spans, right: vec![button(format!("{} Go to file  t", icon::SEARCH), "act:t")], indent: 0 });
    d.gap();
    let b_ = enc_path(branch);
    let same = if path.is_empty() { String::new() } else { format!("/{}", enc_path(path)) };
    d.act('b', "Switch branches", choose("Branch", format!("repos/{full}/branches?per_page=100"), "name", "name", format!("/{full}/tree/{{}}{same}")));
    d.act(
        't',
        "Go to file",
        choose("Go to file", format!("repos/{full}/git/trees/{}?recursive=1", enc(branch)), "path", "path", format!("/{full}/blob/{b_}/{{}}")),
    );
}

fn tree(a: &Ask, full: &str, at: &[&str]) -> Res<Doc> {
    let (branch, path) = split(a, full, at);
    if path.is_empty() {
        return overview(a, full, &branch);
    }
    together!(
        r = info(a, full),
        files = {
            let f = a.c.get(&format!("repos/{full}/contents/{}?ref={}", enc_path(&path), enc(&branch)));
            let l = f.as_ref().ok().filter(|f| f.is_array()).map(|f| last_commits(a, full, &branch, f)).unwrap_or_default();
            f.map(|f| (f, l))
        },
        last = maybe(a.c.get(&format!("repos/{full}/commits?per_page=1&sha={}&path={}", enc(&branch), enc(&path)))),
    );
    let (r, (files, lasts)) = (r?, files?);
    if !files.is_array() {
        return blob(a, full, at);
    }
    let mut d = Doc::new("");
    frame(&mut d, &r, "Code");
    d.title = format!("{full}/{path}");
    crumbs(&mut d, full, &branch, &path);
    let last = last.unwrap_or_default();
    let head = last.at("0");
    let (left, mut right) = last_commit(head, full);
    right.extend([t("   "), ic(icon::HISTORY, GREY), b("History").to(format!("/{full}/commits/{}/{}", enc_path(&branch), enc_path(&path)))]);
    d.open(left, right);
    let up = path.rsplit_once('/').map_or(String::new(), |p| format!("/{}", enc_path(p.0)));
    d.row(format!("/{full}/tree/{}{up}", enc_path(&branch)), vec![ic(icon::DIR, GREY), t("..")], vec![]);
    file_rows(&mut d, &files, &lasts, full, &branch);
    d.close();
    if r.b("permissions.push") {
        d.act('n', "Create new file here", new_file(full, &branch, &path));
        d.act('u', "Upload a file here", Do::Upload { path: format!("repos/{full}/contents/{path}/"), repo_file: true, branch: branch.clone() });
    }
    d.act('h', "History", Do::Go(format!("/{full}/commits/{}/{}", enc_path(&branch), enc_path(&path))));
    let readme = files.as_array().into_iter().flatten().find(|f| f.s("name").to_ascii_lowercase().starts_with("readme")).map(|f| f.s("path").to_string());
    if let Some(p) = readme {
        let raw = a.c.raw(&format!("repos/{full}/contents/{}?ref={}", enc_path(&p), enc(&branch)), "application/vnd.github.raw+json")?;
        d.gap();
        d.open(vec![ic(icon::BOOK, GREY), b(p.rsplit('/').next().unwrap_or(""))], vec![]);
        show_text(&mut d, &p, &String::from_utf8_lossy(&raw), &Base { repo: full.into(), branch, dir: path, html: String::new() });
        d.close();
    }
    Ok(d)
}

const PICTURES: [&str; 6] = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"];

fn blob(a: &Ask, full: &str, at: &[&str]) -> Res<Doc> {
    let (branch, path) = split(a, full, at);
    let api = format!("repos/{full}/contents/{}?ref={}", enc_path(&path), enc(&branch));
    let picture = PICTURES.iter().any(|e| path.to_ascii_lowercase().ends_with(e));
    together!(
        r = info(a, full),
        meta = maybe(a.c.get(&format!("repos/{full}/contents/{}?ref={}", enc_path(path.rsplit_once('/').map_or("", |p| p.0)), enc(&branch)))),
        raw = if picture { Ok(vec![]) } else { a.c.raw(&api, "application/vnd.github.raw+json") },
        last = maybe(a.c.get(&format!("repos/{full}/commits?per_page=1&sha={}&path={}", enc(&branch), enc(&path)))),
    );
    let (r, raw) = (r?, raw?);
    let name = path.rsplit('/').next().unwrap_or("").to_string();
    let beside = meta.unwrap_or_default();
    let meta = beside.as_array().into_iter().flatten().find(|f| f.s("name") == name).cloned().unwrap_or_default();
    let mut d = Doc::new("");
    frame(&mut d, &r, "Code");
    d.title = format!("{full}/{path}");
    crumbs(&mut d, full, &branch, &path);
    let last = last.unwrap_or_default();
    let (b_, p_) = (enc_path(&branch), enc_path(&path));
    file_nav(&mut d, &beside, full, &branch, &path);
    if !last.at("0").is_null() {
        d.plain_box();
        let (left, mut right) = last_commit(last.at("0"), full);
        right.extend([t("   "), ic(icon::HISTORY, GREY), b("History").to(format!("/{full}/commits/{b_}/{p_}"))]);
        d.line(left, right);
        d.close();
        d.gap();
    }
    d.act('h', "History", Do::Go(format!("/{full}/commits/{b_}/{p_}")));
    d.act('B', "Blame", Do::Go(format!("/{full}/blame/{b_}/{p_}")));
    d.act('r', "Raw, in the browser", Do::Browser(format!("https://github.com/{full}/raw/{b_}/{p_}")));
    d.act('d', "Download raw file", Do::Download { path: api.clone(), name: name.clone() });
    let text = String::from_utf8(raw);
    let binary = picture || text.as_ref().map_or(true, |t| t.contains('\0'));
    let push = r.b("permissions.push");
    if push && !meta.is_null() {
        let sha = meta.s("sha");
        if let (false, Ok(t)) = (binary, &text) {
            let put = call("PUT", format!("repos/{full}/contents/{p_}"), json!({ "sha": sha }), "committed");
            let f = vec![
                field("/content", "Content", Kind::Long).b64().is(t.clone()),
                field("/message", "Commit message", Kind::Line).is(format!("Update {name}")).must(),
                field("/branch", "Branch", Kind::Line).is(branch.clone()),
            ];
            d.act('e', "Edit this file", Do::Form(Form { title: format!("Edit {path}"), fields: f, call: put, edit: Some(0), goes: false }));
        }
        d.act(
            'X',
            "Delete this file",
            form(
                format!("Delete {path}"),
                vec![field("/message", "Commit message", Kind::Line).is(format!("Delete {name}")).must()],
                call("DELETE", format!("repos/{full}/contents/{p_}"), json!({ "sha": sha, "branch": branch }), "deleted")
                    .ask(format!("Delete {path} from {branch}?"))
                    .then(Then::Back),
            ),
        );
    }
    let size = bytes(meta.n("size"));
    let md = [".md", ".markdown", ".mdx"].iter().any(|e| name.to_ascii_lowercase().ends_with(e));
    let plain = a.q("plain") == "1";
    let on = |w: &str, to: String, on: bool| if on { button(w, to) } else { grey(format!(" {w} ")).to(to) };
    let mut left = Vec::new();
    if md && !binary {
        left.push(on("Preview", a.with("plain", ""), !plain));
    }
    left.push(on("Code", if md { a.with("plain", "1") } else { a.route.to_string() }, !md || plain));
    left.push(on("Blame", format!("/{full}/blame/{b_}/{p_}"), false));
    let lines_n = text.as_ref().map_or(0, |t| t.lines().count());
    let loc = text.as_ref().map_or(0, |t| t.lines().filter(|l| !l.trim().is_empty()).count());
    left.push(grey(if binary { format!("  {size}") } else { format!("  {lines_n} lines ({loc} loc) · {size}") }));
    let mut right = vec![button("Raw", "act:r"), button(icon::COPY.to_string(), "act:Y"), button(icon::DOWNLOAD.to_string(), "act:d")];
    if push && !binary {
        right.extend([t(" "), button(icon::PENCIL.to_string(), "act:e"), button(icon::TRASH.to_string(), "act:X")]);
    }
    d.open(left, right);
    if picture {
        d.item(Item::default());
        d.put(Block::Pic { src: format!("api:{api}"), alt: name, link: None, indent: 0, want: Want::default() });
        d.close();
        return Ok(d);
    }
    let Ok(text) = text.as_ref().map(|t| t.as_str()).map_err(|_| ()).and_then(|t| if binary { Err(()) } else { Ok(t) }) else {
        d.say(vec![grey("Binary file: "), c("download it", BLUE).to("act:d")]);
        d.close();
        return Ok(d);
    };
    d.act('Y', "Copy raw file", Do::Copy(text.to_string()));
    if md {
        d.act('m', if plain { "Preview" } else { "Code" }, Do::Go(a.with("plain", if plain { "" } else { "1" })));
        if !plain {
            let dir = path.rsplit_once('/').map_or("", |p| p.0).to_string();
            markdown(&mut d, text, &Base { repo: full.into(), branch, dir, html: String::new() }, None);
            d.close();
            return Ok(d);
        }
    }
    let lines = code::highlight(&code::of_file(&path), text.strip_suffix('\n').unwrap_or(text));
    let w = lines.len().to_string().len().max(3);
    for (i, l) in lines.into_iter().take(20_000).enumerate() {
        let n = i + 1;
        let words: String = l.iter().map(|s| s.text.as_str()).collect();
        d.item(Item {
            anchor: format!("L{n}"),
            words,
            acts: vec![act('\n', "Copy a link to this line", Do::Copy(web(&format!("/{full}/blob/{b_}/{p_}#L{n}"))))],
            ..Item::default()
        });
        d.put(Block::Raw { gutter: vec![c(format!("{n:>w$}  "), [101, 108, 118])], spans: l, bg: None, indent: 0 });
    }
    d.close();
    Ok(d)
}

/// The files beside this one, as the tree next to it.
fn file_nav(d: &mut Doc, files: &Value, full: &str, branch: &str, path: &str) {
    let mut f: Vec<&Value> = files.as_array().into_iter().flatten().collect();
    f.sort_by_key(|v| (v.s("type") != "dir", v.s("name").to_lowercase()));
    let dir = path.rsplit_once('/').map_or("", |p| p.0);
    let b_ = enc_path(branch);
    d.nav_quiet = true;
    d.nav_head(if dir.is_empty() { full.split('/').next_back().unwrap_or("") } else { dir });
    if !dir.is_empty() {
        let up = dir.rsplit_once('/').map_or(String::new(), |p| format!("/{}", enc_path(p.0)));
        d.nav(icon::DIR, "..", format!("/{full}/tree/{b_}{up}"), false);
    }
    for v in f.into_iter().take(300) {
        let dir = v.s("type") == "dir";
        d.nav(
            if dir { icon::DIR } else { icon::FILE },
            v.s("name"),
            format!("/{full}/{}/{b_}/{}", if dir { "tree" } else { "blob" }, enc_path(v.s("path"))),
            v.s("path") == path,
        );
    }
}

fn blame(a: &Ask, full: &str, at: &[&str]) -> Res<Doc> {
    let (branch, path) = split(a, full, at);
    let (o, name) = full.split_once('/').unwrap_or((full, ""));
    together!(
        r = info(a, full),
        v = a.c.graphql(
            "query($o:String!,$r:String!,$b:String!,$p:String!){repository(owner:$o,name:$r){object(expression:$b){...on Commit{blame(path:$p){ranges{startingLine endingLine commit{oid messageHeadline committedDate author{name user{login}}}}}}}}}",
            json!({ "o": o, "r": name, "b": branch, "p": path })
        ),
        raw = a.c.raw(&format!("repos/{full}/contents/{}?ref={}", enc_path(&path), enc(&branch)), "application/vnd.github.raw+json"),
    );
    let (r, v, raw) = (r?, v?, raw?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Code");
    d.title = format!("{full}/{path} · blame");
    crumbs(&mut d, full, &branch, &path);
    let (b_, p_) = (enc_path(&branch), enc_path(&path));
    d.open(vec![grey(" Code ").to(format!("/{full}/blob/{b_}/{p_}")), button("Blame", a.route)], vec![b("History").to(format!("/{full}/commits/{b_}/{p_}"))]);
    let lines = code::highlight(&code::of_file(&path), String::from_utf8_lossy(&raw).trim_end_matches('\n'));
    for g in v.a("repository.object.blame.ranges") {
        let (from, to) = (g.n("startingLine").max(1) as usize, g.n("endingLine") as usize);
        let who = if g.s("commit.author.user.login").is_empty() { g.s("commit.author.name") } else { g.s("commit.author.user.login") };
        d.item(Item { go: Some(format!("/{full}/commit/{}", g.s("commit.oid"))), mark: true, ..Item::default() });
        for (i, l) in lines.iter().enumerate().take(to).skip(from - 1) {
            let note = if i + 1 == from {
                format!(
                    "{} {} {}",
                    crate::text::fit(&ago(g.s("commit.committedDate")), 13),
                    crate::text::fit(who, 14),
                    crate::text::fit(g.s("commit.messageHeadline"), 21)
                )
            } else {
                " ".repeat(50)
            };
            d.put(Block::Raw { gutter: vec![grey(note), c(format!(" {:>5} ", i + 1), FAINT)], spans: l.clone(), bg: None, indent: 0 });
        }
    }
    d.close();
    Ok(d)
}

fn commits(a: &Ask, full: &str, at: &[&str]) -> Res<Doc> {
    let (branch, path) = if at.is_empty() { (String::new(), String::new()) } else { split(a, full, at) };
    let mut ask = format!("repos/{full}/commits?per_page=50");
    if !branch.is_empty() {
        ask += &format!("&sha={}", enc(&branch));
    }
    if !path.is_empty() {
        ask += &format!("&path={}", enc(&path));
    }
    for k in ["author", "since", "until"] {
        if !a.q(k).is_empty() {
            ask += &format!("&{k}={}", enc(a.q(k)));
        }
    }
    together!(r = info(a, full), v = a.c.list(a.next.unwrap_or(&ask)));
    let (r, (v, next)) = (r?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Code");
    let branch = if branch.is_empty() { r.s("default_branch").to_string() } else { branch };
    d.title = format!("{full} · commits of {}", if path.is_empty() { &branch } else { &path });
    let to = if path.is_empty() { format!("/{full}/commits/{{}}") } else { format!("/{full}/commits/{{}}/{}", enc_path(&path)) };
    d.act('b', "Switch branches", choose("Branch", format!("repos/{full}/branches?per_page=100"), "name", "name", to));
    if a.next.is_none() {
        d.name(if path.is_empty() { "Commits".to_string() } else { format!("History for {path}") }, vec![]);
        d.line(
            vec![button(format!("{} {branch} {}", icon::BRANCH, icon::DOWN), "act:b")],
            vec![button(format!("{} Author and date {}", icon::PEOPLE, icon::DOWN), "act:f")],
        );
    }
    d.act(
        'f',
        "Author and date",
        Do::Form(Form {
            title: "Commits".into(),
            fields: vec![
                field("author", "By (name or mail)", Kind::Line).is(a.q("author")),
                field("since", "Since (2026-01-31)", Kind::Line).is(a.q("since")),
                field("until", "Until", Kind::Line).is(a.q("until")),
            ],
            call: call("GET", a.route.split('?').next().unwrap_or(""), Value::Null, ""),
            edit: None,
            goes: true,
        }),
    );
    let mut day = String::new();
    for x in v.as_array().into_iter().flatten() {
        let on = x.s("commit.committer.date").get(..10).unwrap_or("");
        if on != day {
            if d.boxes > 0 {
                d.close();
            }
            d.gap();
            d.line(vec![ic(icon::COMMIT, GREY), grey(format!("Commits on {}", date(on)))], vec![]);
            d.plain_box();
        }
        day = on.to_string();
        commit_row(&mut d, x, full);
        d.act_here('b', "Browse the repository at this point", Do::Go(format!("/{full}/tree/{}", x.s("sha"))));
    }
    if d.boxes > 0 {
        d.close();
    }
    d.next = next;
    Ok(d)
}

/// A changed file in the menu beside its diff.
pub fn file_entry(d: &mut Doc, f: &Value) {
    let name = f.s("filename");
    let short = name.rsplit('/').next().unwrap_or(name);
    let color = match f.s("status") {
        "added" => GREEN,
        "removed" => RED,
        "renamed" => YELLOW,
        _ => GREY,
    };
    d.nav(icon::DIFF, short, format!("#{name}"), false);
    let n = d.nav.last_mut().expect("just added");
    (n.icon, n.count) = (Some((icon::DIFF, color)), format!("+{} −{}", f.n("additions"), f.n("deletions")));
}

/// The files of a commit, a comparison or a pull request. `at` adds what
/// belongs to a line: its actions, and the comments under it.
pub fn diff(d: &mut Doc, files: &[Value], full: &str, sha: &str, mut at: impl FnMut(&mut Doc, &str, &code::DiffLine, &mut Vec<Act>, bool)) {
    let (add, del) = files.iter().fold((0, 0), |(x, y), f| (x + f.n("additions"), y + f.n("deletions")));
    let part = |n: i64| if add + del > 0 { (n * 5 / (add + del)) as usize } else { 0 };
    d.gap();
    d.line(
        vec![b(plural(files.len() as i64, "changed file")), grey(" with "), c(format!("+{add} "), GREEN), c(format!("−{del} "), RED)],
        vec![c("■".repeat(part(add)), GREEN), c("■".repeat(part(del)), RED), c("■".repeat(5 - part(add) - part(del)), FAINT), grey("   } next file")],
    );
    for f in files {
        let name = f.s("filename");
        d.free(Block::Gap);
        d.item(Item { go: Some(format!("/{full}/blob/{sha}/{}", enc_path(name))), mark: true, anchor: name.into(), ..Item::default() });
        let mut left = vec![ic(icon::DOWN, GREY)];
        if f.s("status") == "renamed" {
            left.push(grey(format!("{} → ", f.s("previous_filename"))));
        }
        left.push(b(name));
        match f.s("status") {
            "added" => left.extend([t("  "), pill("New", GREEN)]),
            "removed" => left.extend([t("  "), pill("Deleted", RED)]),
            _ => {}
        }
        d.put(Block::Open { head: true, color: FAINT });
        d.put(Block::Row { left, right: vec![c(format!("+{} ", f.n("additions")), GREEN), c(format!("−{}", f.n("deletions")), RED)], indent: 0 });
        d.free(Block::Split);
        let lang = code::of_file(name);
        let patch = code::patch(f.s("patch"));
        if patch.is_empty() {
            let why = if f.n("changes") > 0 { "Large diffs are not rendered by default." } else { "Binary file, or moved without changes." };
            if PICTURES.iter().any(|e| name.to_ascii_lowercase().ends_with(e)) && f.s("status") != "removed" {
                d.put(Block::Pic {
                    src: format!("api:repos/{full}/contents/{}?ref={sha}", enc_path(name)),
                    alt: name.into(),
                    link: None,
                    indent: 0,
                    want: Want::default(),
                });
            } else {
                d.put(Block::Row { left: vec![grey(why)], right: vec![], indent: 2 });
            }
        }
        for l in &patch {
            let mut acts = Vec::new();
            at(d, name, l, &mut acts, false);
            d.item(Item { acts, words: l.text.clone(), anchor: format!("{name}:{}", l.new), ..Item::default() });
            d.put(code::diff_block(l, &lang));
            at(d, name, l, &mut Vec::new(), true);
        }
        d.free(Block::Close);
    }
}

fn commit(a: &Ask, full: &str, sha: &str) -> Res<Doc> {
    let sha = sha.trim_end_matches(".patch").trim_end_matches(".diff");
    let api = format!("repos/{full}/commits/{sha}");
    let first = a.next.is_none();
    together!(
        r = info(a, full),
        v = a.c.list(a.next.unwrap_or(&api)),
        notes = maybe(if first { a.c.list_as(&format!("{api}/comments?per_page=100"), FULL).map(|x| x.0) } else { Ok(Value::Null) }),
        checks = maybe(if first { a.c.get(&format!("{api}/check-runs?per_page=100")) } else { Ok(Value::Null) }),
    );
    let (r, (v, next)) = (r?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Code");
    d.next = next;
    let sha = v.s("sha").to_string();
    let message = v.s("commit.message");
    d.title = format!("{full} · {}", sha.get(..7).unwrap_or(""));
    if first {
        d.name("Commit", vec![button(format!("{} Browse files", icon::CODE), "act:t")]);
        d.open(title(first_line(message), ""), vec![]);
        let more = message.split_once('\n').map_or("", |m| m.1).trim();
        if !more.is_empty() {
            d.say(vec![t(more)]);
            d.split();
        }
        let mut left = committer(&v);
        left.push(grey(format!(" committed {}", ago(v.s("commit.author.date")))));
        if v.b("commit.verification.verified") {
            left.extend([t("  "), pill("Verified", GREEN)]);
        }
        let mut right = Vec::new();
        for p in v.a("parents") {
            right.extend([grey("parent "), c(p.s("sha").get(..7).unwrap_or(""), BLUE).to(format!("/{full}/commit/{}", p.s("sha"))), t("  ")]);
        }
        right.extend([grey("commit "), b(sha.get(..7).unwrap_or(""))]);
        d.line(left, right);
        d.close();
        d.nav_quiet = true;
        d.nav_head("Files");
        for f in v.a("files") {
            file_entry(&mut d, f);
        }
        talk::checks(&mut d, &checks.unwrap_or_default(), full, true);
    }
    d.act('t', "Browse files", Do::Go(format!("/{full}/tree/{sha}")));
    d.act('Y', "Copy the full SHA", Do::Copy(sha.clone()));
    d.act(
        'c',
        "Comment",
        form(
            "Comment on the commit",
            vec![field("/body", "Comment", Kind::Long).must()],
            call("POST", format!("repos/{full}/commits/{sha}/comments"), json!({}), "sent"),
        ),
    );
    if r.b("permissions.push") {
        d.act('b', "new branch here", new_branch(full, &sha));
        d.act(
            'T',
            "New tag here",
            form(
                "New tag",
                vec![field("/ref", "Name", Kind::Line).is("refs/tags/").must()],
                call("POST", format!("repos/{full}/git/refs"), json!({ "sha": sha }), "tagged"),
            ),
        );
    }
    let post = format!("repos/{full}/commits/{sha}/comments");
    diff(&mut d, v.a("files"), full, &sha, |_, path, l, acts, _| {
        if l.side != code::Side::Hunk {
            // (the API counts lines of the patch here; the line itself works for new ones)
            acts.push(act(
                'c',
                "comment on this line",
                form(
                    format!("{path}:{}", l.new),
                    vec![field("/body", "Comment", Kind::Long).must()],
                    call("POST", post.clone(), json!({ "path": path, "line": l.new }), "sent"),
                ),
            ));
        }
    });
    let notes = notes.unwrap_or_default();
    if notes.as_array().is_some_and(|n| !n.is_empty()) {
        d.gap();
        d.line(vec![b("Comments")], vec![]);
        for n in notes.as_array().into_iter().flatten() {
            talk::comment(&mut d, n, full, &format!("repos/{full}/comments/{}", n.n("id")), a, r.b("permissions.push"));
        }
    }
    Ok(d)
}

fn compare(a: &Ask, full: &str, spec: &str) -> Res<Doc> {
    let r = info(a, full)?;
    let mut d = Doc::new("");
    let ask = form_compare(full, r.s("default_branch"), spec);
    if spec.is_empty() {
        frame(&mut d, &r, "Code");
        d.with(vec![act('\n', "choose", ask)], vec![green("Choose what to compare", "")], vec![]);
        return Ok(d);
    }
    let spec = if spec.contains("..") { spec.to_string() } else { format!("{}...{spec}", r.s("default_branch")) };
    let (base, head) = spec.split_once("...").or_else(|| spec.split_once("..")).unwrap_or(("", ""));
    let v = a.c.get(&format!("repos/{full}/compare/{}...{}?per_page=100", enc(base), enc(head).replace("%3A", ":")))?;
    frame(&mut d, &r, "Code");
    d.title = format!("{full} · {base} … {head}");
    d.name("Comparing changes", vec![green("Create pull request", "act:p")]);
    d.act('f', "Compare others", ask);
    d.act('p', "Create pull request", talk::new_pull(full, base, head));
    d.plain_box();
    d.line(
        vec![
            ic(icon::PULL, GREY),
            button(format!("base: {base} {}", icon::DOWN), "act:f"),
            grey(format!(" {} ", icon::LEFT)),
            button(format!("compare: {head} {}", icon::DOWN), "act:f"),
        ],
        vec![grey(format!("{} ahead, {} behind", v.n("ahead_by"), v.n("behind_by")))],
    );
    d.close();
    if v.a("commits").is_empty() {
        d.gap();
        d.say(vec![b("There isn't anything to compare.")]);
    } else {
        d.gap();
        d.open(vec![ic(icon::COMMIT, GREY), b(plural(v.n("total_commits"), "commit"))], vec![]);
        v.a("commits").iter().for_each(|x| commit_row(&mut d, x, full));
        d.close();
    }
    let sha = v.a("commits").last().map_or(head, |x| x.s("sha")).to_string();
    diff(&mut d, v.a("files"), full, &sha, |_, _, _, _, _| {});
    Ok(d)
}

fn form_compare(full: &str, base: &str, spec: &str) -> Do {
    let (b, h) = spec.split_once("...").unwrap_or((base, ""));
    form(
        "Compare",
        vec![field("{base}", "From (branch, tag, commit)", Kind::Line).is(b).must(), field("{head}", "To (also owner:branch)", Kind::Line).is(h).must()],
        call("PAGE", format!("/{full}/compare/{{base}}...{{head}}"), Value::Null, ""),
    )
}

fn branches(a: &Ask, full: &str) -> Res<Doc> {
    let (o, name) = full.split_once('/').unwrap_or((full, ""));
    together!(
        r = info(a, full),
        v = a.c.graphql(
            "query($o:String!,$r:String!,$a:String,$b:String!){repository(owner:$o,name:$r){refs(refPrefix:\"refs/heads/\",first:60,after:$a,orderBy:{field:TAG_COMMIT_DATE,direction:DESC}){pageInfo{hasNextPage endCursor} nodes{id name compare(headRef:$b){aheadBy behindBy} branchProtectionRule{id} associatedPullRequests(first:1,states:[OPEN,MERGED]){nodes{number state}} target{oid ...on Commit{messageHeadline committedDate author{name user{login}} statusCheckRollup{state}}}}}}}",
            json!({ "o": o, "r": name, "a": a.next, "b": "HEAD" })
        ),
    );
    let (r, v) = (r?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Code");
    d.title = format!("{full} · branches");
    let main = r.s("default_branch").to_string();
    let push = r.b("permissions.push");
    if push {
        d.act('n', "New branch", new_branch(full, &main));
    }
    if a.next.is_none() {
        d.name("Branches", if push { vec![green("New branch", "act:n")] } else { vec![] });
    }
    d.list(a.next.is_none(), vec![b("Branch")], vec![grey("Updated")]);
    d.act('f', "Compare", form_compare(full, &main, ""));
    for x in v.a("repository.refs.nodes") {
        let n = x.s("name");
        let who = if x.s("target.author.user.login").is_empty() { x.s("target.author.name") } else { x.s("target.author.user.login") };
        let mut left = vec![ic(icon::BRANCH, GREY), c(format!(" {n} "), BLUE).on(dim(BLUE))];
        if n == main {
            left.extend([t("  "), pill("Default", GREY)]);
        } else {
            // (the comparison is of the default branch with this one)
            left.push(grey(format!("  {} behind, {} ahead", x.n("compare.aheadBy"), x.n("compare.behindBy"))));
        }
        if !x.at("branchProtectionRule").is_null() {
            left.push(grey(format!("  {} protected", icon::LOCK)));
        }
        d.between();
        let pr = x.at("associatedPullRequests.nodes.0");
        if !pr.is_null() {
            left.push(c(format!("  {} #{}", icon::PULL, pr.n("number")), if pr.s("state") == "MERGED" { PURPLE } else { GREEN }));
        }
        left.push(talk::rollup(x.s("target.statusCheckRollup.state")));
        d.row(format!("/{full}/tree/{}", enc_path(n)), left, vec![grey(format!("{who}  {}", ago(x.s("target.committedDate"))))]);
        d.sub(vec![grey(x.s("target.messageHeadline"))]);
        d.act_here('h', "commits", Do::Go(format!("/{full}/commits/{}", enc_path(n))));
        if n != main {
            d.act_here('f', format!("compare with {main}"), Do::Go(format!("/{full}/compare/{}...{}", enc_path(&main), enc_path(n))));
            if push {
                d.act_here('p', "open a pull request", talk::new_pull(full, &main, n));
                d.act_here(
                    'R',
                    "rename",
                    form(
                        format!("Rename {n}"),
                        vec![field("/new_name", "Name", Kind::Line).is(n).must()],
                        call("POST", format!("repos/{full}/branches/{}/rename", enc_path(n)), json!({}), "renamed"),
                    ),
                );
                d.act_here(
                    'X',
                    "delete",
                    Do::Call(
                        call("DELETE", format!("repos/{full}/git/refs/heads/{}", enc_path(n)), Value::Null, format!("{n} is deleted"))
                            .ask(format!("Delete the branch {n}?")),
                    ),
                );
            }
        }
        if !pr.is_null() {
            d.act_here('p', format!("its pull request #{}", pr.n("number")), Do::Go(format!("/{full}/pull/{}", pr.n("number"))));
        }
        if r.b("permissions.admin") && n != main {
            d.act_here(
                'M',
                "make it the default",
                Do::Call(
                    call("PATCH", format!("repos/{full}"), json!({ "default_branch": n }), format!("{n} is the default"))
                        .ask(format!("Make {n} the default branch?")),
                ),
            );
        }
    }
    none(&mut d, "There are no branches.");
    d.close();
    d.next = cursor(&v, "repository.refs");
    Ok(d)
}

fn tags(a: &Ask, full: &str) -> Res<Doc> {
    together!(r = info(a, full), v = a.c.list(a.next.unwrap_or(&format!("repos/{full}/tags?per_page=100"))));
    let (r, (v, next)) = (r?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Code");
    d.title = format!("{full} · tags");
    if a.next.is_none() {
        d.name("Tags", vec![button("Releases", format!("/{full}/releases")), button("Tags", a.route)]);
    }
    d.list(a.next.is_none(), vec![ic(icon::TAG, GREY), b("Tags")], vec![]);
    for x in v.as_array().into_iter().flatten() {
        let n = x.s("name");
        d.row(format!("/{full}/tree/{}", enc_path(n)), vec![b(n)], vec![ic(icon::COMMIT, GREY), grey(x.s("commit.sha").get(..7).unwrap_or(""))]);
        d.act_here('r', "its release", Do::Go(format!("/{full}/releases/tag/{}", enc_path(n))));
        d.act_here(
            'd',
            "download the source",
            Do::Download { path: format!("repos/{full}/tarball/{}", enc_path(n)), name: format!("{}-{n}.tar.gz", r.s("name")) },
        );
        if r.b("permissions.push") {
            d.act_here(
                'X',
                "delete",
                Do::Call(
                    call("DELETE", format!("repos/{full}/git/refs/tags/{}", enc_path(n)), Value::Null, format!("{n} is deleted"))
                        .ask(format!("Delete the tag {n}?")),
                ),
            );
        }
    }
    none(&mut d, "There aren't any tags here.");
    d.close();
    d.next = next;
    Ok(d)
}

fn people_of(a: &Ask, full: &str, what: &str, title: &str) -> Res<Doc> {
    together!(r = info(a, full), v = a.c.list(a.next.unwrap_or(&format!("repos/{full}/{what}?per_page=60"))));
    let (r, (v, next)) = (r?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Code");
    d.title = format!("{full} · {}", title.to_lowercase());
    if a.next.is_none() {
        d.name(title, vec![]);
    }
    v.as_array().into_iter().flatten().for_each(|u| user_row(&mut d, u));
    none(&mut d, "nobody yet");
    d.next = next;
    Ok(d)
}

fn forks(a: &Ask, full: &str) -> Res<Doc> {
    let sort = if a.q("sort").is_empty() { "newest" } else { a.q("sort") };
    together!(r = info(a, full), v = a.c.list(a.next.unwrap_or(&format!("repos/{full}/forks?per_page=60&sort={sort}"))));
    let (r, (v, next)) = (r?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Insights");
    d.title = format!("{full} · forks");
    insights::nav(&mut d, full, "Forks");
    if a.next.is_none() {
        d.name("Forks", vec![button(format!("{} Sort {}", icon::SORT, icon::DOWN), "act:f")]);
    }
    d.act(
        'f',
        "order…",
        Do::Menu(
            [("newest", "newest"), ("stargazers", "stars"), ("watchers", "watchers"), ("oldest", "oldest")]
                .iter()
                .map(|(k, w)| act(' ', *w, Do::Go(a.with("sort", k))))
                .collect(),
        ),
    );
    v.as_array().into_iter().flatten().for_each(|x| repo_row(&mut d, x, false));
    none(&mut d, "no forks");
    d.next = next;
    Ok(d)
}

/// Columns of eighths of a block, the highest one eight.
pub fn bars(v: &[i64]) -> String {
    let max = v.iter().copied().max().unwrap_or(0).max(1);
    v.iter().map(|x| if *x == 0 { ' ' } else { ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][((x * 7 + max - 1) / max) as usize] }).collect()
}

fn activity(a: &Ask, full: &str) -> Res<Doc> {
    together!(r = info(a, full), v = a.c.list(a.next.unwrap_or(&format!("repos/{full}/activity?per_page=60"))));
    let (r, (v, next)) = (r?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Code");
    d.title = format!("{full} · activity");
    if a.next.is_none() {
        d.name("Activity", vec![]);
    }
    for x in v.as_array().into_iter().flatten() {
        let branch = x.s("ref").trim_start_matches("refs/heads/");
        let go = match x.s("activity_type") {
            "branch_creation" | "branch_deletion" => format!("/{full}/branches"),
            _ => format!("/{full}/compare/{}...{}", x.s("before"), x.s("after")),
        };
        let mut left = who(x.at("actor"));
        left.extend([grey(format!(" {} ", x.s("activity_type").replace('_', " "))), c(format!(" {branch} "), BLUE).on(dim(BLUE))]);
        d.between();
        d.row(go, left, vec![grey(ago(x.s("timestamp")))]);
    }
    d.next = next;
    Ok(d)
}

/// The wiki is a git repository of its own, without an API.
fn wiki(a: &Ask, full: &str) -> Res<Doc> {
    let r = info(a, full)?;
    let mut d = Doc::new("");
    frame(&mut d, &r, "Wiki");
    d.name("Wiki", vec![]);
    d.say(vec![t("A wiki is a git repository of its own; GitHub's API does not read it.")]);
    d.gap();
    d.with(
        vec![act('\n', "clone", Do::Clone { url: format!("git@github.com:{full}.wiki.git"), name: format!("{}.wiki", r.s("name")) })],
        vec![button(format!("{} Clone this wiki", icon::DOWNLOAD), "")],
        vec![],
    );
    d.with(vec![act('\n', "open", Do::Browser(web(a.route)))], vec![button(format!("{} Read it in the browser", icon::GLOBE), "")], vec![]);
    Ok(d)
}
