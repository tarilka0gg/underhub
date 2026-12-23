//! Actions, releases, deployments and packages.

use super::repo::{frame, info};
use super::*;
use crate::code;
use crate::gh::enc_path;
use crate::md::body_of;

pub fn state(status: &str, end: &str) -> Span {
    match (status, end) {
        (_, "success") => ic(icon::CHECK, GREEN),
        (_, "failure" | "timed_out" | "startup_failure") => ic(icon::X, RED),
        (_, "cancelled" | "stale") => ic(icon::BLOCKED, GREY),
        (_, "skipped" | "neutral") => ic(icon::SKIP, GREY),
        (_, "action_required") => ic(icon::ALERT, YELLOW),
        ("queued" | "waiting" | "pending" | "requested", _) => ic(icon::CLOCK, YELLOW),
        _ => ic(icon::DOT, YELLOW),
    }
}

fn run_acts(d: &mut Doc, x: &Value, full: &str, push: bool, on_page: bool) {
    if !push {
        return;
    }
    let api = format!("repos/{full}/actions/runs/{}", x.n("id"));
    let mut put = |k: char, w: &str, what: Do| if on_page { d.act(k, w, what) } else { d.act_here(k, w, what) };
    if x.s("status") == "completed" {
        put('R', "Re-run all jobs", Do::Call(call("POST", format!("{api}/rerun"), Value::Null, "running again")));
        if x.s("conclusion") != "success" {
            put('F', "Re-run failed jobs", Do::Call(call("POST", format!("{api}/rerun-failed-jobs"), Value::Null, "running again")));
        }
        put(
            'X',
            "Delete workflow run",
            Do::Call(call("DELETE", api.clone(), Value::Null, "deleted").ask("Delete this run and its logs?").then(if on_page {
                Then::Back
            } else {
                Then::Refresh
            })),
        );
    } else {
        put('x', "Cancel workflow", Do::Call(call("POST", format!("{api}/cancel"), Value::Null, "stopping")));
        if x.s("status") == "action_required" || x.s("conclusion") == "action_required" {
            put('A', "Approve and run", Do::Call(call("POST", format!("{api}/approve"), Value::Null, "it may run")));
        }
    }
}

/// The menu of the Actions tab.
fn flows_nav(d: &mut Doc, flows: &Value, full: &str, file: &str, page: &str) {
    d.nav_head("Actions");
    d.nav(icon::PLAY, "All workflows", format!("/{full}/actions"), file.is_empty() && page.is_empty());
    for w in flows.a("workflows") {
        let name = w.s("path").rsplit('/').next().unwrap_or("");
        let here = file == name || file == w.n("id").to_string();
        // (GitHub's own have no file: they go by their number)
        let to = if w.s("path").starts_with("dynamic/") { w.n("id").to_string() } else { name.to_string() };
        d.nav(icon::WORKFLOW, w.s("name"), format!("/{full}/actions/workflows/{to}"), here);
        if w.s("state") != "active" {
            d.nav.last_mut().expect("just added").count = "off".into();
        }
    }
    d.nav_head("Management");
    d.nav(icon::CACHE, "Caches", format!("/{full}/actions/caches"), page == "caches");
    d.nav(icon::ROCKET, "Deployments", format!("/{full}/deployments"), page == "deployments");
}

/// Runs of all workflows, or of one (its file's name or number).
pub fn runs(a: &Ask, full: &str, file: &str) -> Res<Doc> {
    let mut q = String::new();
    for k in ["branch", "event", "status", "actor"] {
        if !a.q(k).is_empty() {
            q += &format!("&{k}={}", enc(a.q(k)));
        }
    }
    let at = if file.is_empty() {
        format!("repos/{full}/actions/runs?per_page=40{q}")
    } else {
        format!("repos/{full}/actions/workflows/{file}/runs?per_page=40{q}")
    };
    together!(r = info(a, full), flows = maybe(a.c.get(&format!("repos/{full}/actions/workflows?per_page=100"))), v = a.c.list(a.next.unwrap_or(&at)));
    let (r, flows, (v, next)) = (r?, flows?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Actions");
    let push = r.b("permissions.push");
    flows_nav(&mut d, &flows, full, file, "");
    let flow = flows.a("workflows").iter().find(|w| !file.is_empty() && (w.s("path").rsplit('/').next() == Some(file) || file == w.n("id").to_string()));
    if let Some(w) = flow {
        let api = format!("repos/{full}/actions/workflows/{}", w.n("id"));
        let off = w.s("state") != "active";
        if push {
            d.act(
                'r',
                "Run workflow",
                form(
                    format!("Run {}", w.s("name")),
                    vec![
                        field("/ref", "Use workflow from (branch or tag)", Kind::Line).is(r.s("default_branch")).must(),
                        field("{inputs}", "Inputs, one name=value a line", Kind::Long),
                    ],
                    call("POST", format!("{api}/dispatches"), json!({}), "asked to run"),
                ),
            );
            d.act(
                'T',
                if off { "Enable workflow" } else { "Disable workflow" },
                Do::Call(call("PUT", format!("{api}/{}", if off { "enable" } else { "disable" }), Value::Null, if off { "enabled" } else { "disabled" })),
            );
        }
        d.act('e', "View workflow file", Do::Go(format!("/{full}/blob/{}/{}", enc_path(r.s("default_branch")), enc_path(w.s("path")))));
        if a.next.is_none() {
            let mut buttons = vec![button("View file", "act:e")];
            if push {
                buttons.extend([t(" "), green("Run workflow", "act:r")]);
            }
            d.name(w.s("name"), buttons);
            if off {
                d.say(vec![c("This workflow is disabled.", YELLOW)]);
                d.gap();
            }
        }
    } else if a.next.is_none() {
        d.name("All workflows", vec![grey("Showing runs from all workflows")]);
    }
    let many_ = v.n("total_count");
    let mut right = Vec::new();
    for (k, w) in [("event", "Event"), ("status", "Status"), ("branch", "Branch"), ("actor", "Actor")] {
        let on = a.q(k);
        right.push(if on.is_empty() { grey(format!("  {w} {} ", icon::DOWN)) } else { c(format!("  {w}: {on}"), BLUE) }.to("act:f"));
    }
    d.list(a.next.is_none(), vec![b(format!("{} workflow runs", many(many_)))], right);
    d.act(
        'f',
        "Filter runs",
        Do::Form(Form {
            title: "Filter workflow runs".into(),
            fields: vec![
                field("branch", "Branch", Kind::Line).is(a.q("branch")),
                field(
                    "status",
                    "Status",
                    pick(&[
                        ("", "any status"),
                        ("success", "success"),
                        ("failure", "failure"),
                        ("in_progress", "in progress"),
                        ("queued", "queued"),
                        ("cancelled", "cancelled"),
                    ]),
                )
                .is(a.q("status")),
                field("event", "Event (push, pull_request, schedule…)", Kind::Line).is(a.q("event")),
                field("actor", "Actor", Kind::Line).is(a.q("actor")),
            ],
            call: call("GET", a.route.split('?').next().unwrap_or(""), Value::Null, ""),
            edit: None,
            goes: true,
        }),
    );
    d.act('C', "Caches", Do::Go(format!("/{full}/actions/caches")));
    for x in v.a("workflow_runs") {
        let done = x.s("status") == "completed";
        d.between();
        d.item(Item { go: Some(format!("/{full}/actions/runs/{}", x.n("id"))), ..Item::default() });
        d.put(Block::Cells {
            a: vec![state(x.s("status"), x.s("conclusion")), b(first_line(x.s("display_title")))],
            b: vec![c(format!(" {} ", x.s("head_branch")), BLUE).on(dim(BLUE))],
            right: vec![grey(format!("{} {}", icon::CLOCK, ago(x.s("created_at"))))],
            share: 68,
        });
        let mut left = vec![b(x.s("name")), grey(format!(" #{}: ", x.n("run_number")))];
        left.push(grey(match x.s("event") {
            "push" => format!("Commit {} pushed by ", x.s("head_sha").get(..7).unwrap_or("")),
            "pull_request" | "pull_request_target" => "Pull request by ".to_string(),
            "schedule" => "Scheduled, by ".into(),
            "workflow_dispatch" => "Manually run by ".into(),
            e => format!("{} by ", e.replace('_', " ")),
        }));
        left.push(b(x.s("actor.login")));
        d.put(Block::Row { left, right: vec![grey(took(x.s("run_started_at"), if done { x.s("updated_at") } else { "" }))], indent: 2 });
        run_acts(&mut d, x, full, push, false);
        if x.s("status") != "completed" {
            d.again = Some(15);
        }
    }
    if v.a("workflow_runs").is_empty() {
        d.say(vec![b("There are no workflow runs yet.")]);
    }
    d.close();
    d.next = next;
    Ok(d)
}

pub fn run(a: &Ask, full: &str, id: &str) -> Res<Doc> {
    let api = format!("repos/{full}/actions/runs/{id}");
    together!(
        r = info(a, full),
        x = a.c.get(&api),
        jobs = a.c.get(&format!("{api}/jobs?per_page=100")),
        files = maybe(a.c.get(&format!("{api}/artifacts?per_page=100"))),
        wait = maybe(a.c.get(&format!("{api}/pending_deployments")))
    );
    let (r, x, jobs) = (r?, x?, jobs?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Actions");
    d.title = format!("{full} · {} #{}", x.s("name"), x.n("run_number"));
    jobs_nav(&mut d, &jobs, full, id, "");
    let flow = format!("/{full}/actions/workflows/{}", x.n("workflow_id"));
    d.line(vec![grey(format!("{} {}", icon::LEFT, x.s("name"))).to(flow)], vec![]);
    let again = match (r.b("permissions.push"), x.s("status") == "completed") {
        (false, _) => vec![],
        (_, true) => vec![button(format!("{} Re-run all jobs", icon::SYNC), "act:R")],
        _ => vec![button("Cancel workflow", "act:x")],
    };
    d.name(first_line(x.s("display_title")), again);
    d.blocks.insert(
        d.blocks.len() - 1,
        (
            Block::Row {
                left: vec![state(x.s("status"), x.s("conclusion")), grey(format!("{} #{}", x.s("name"), x.n("run_number")))],
                right: vec![],
                indent: 0,
            },
            None,
        ),
    );
    let files = files.unwrap_or_default();
    d.plain_box();
    let mut left = vec![grey(format!("Triggered via {} {}  ", x.s("event").replace('_', " "), ago(x.s("created_at"))))];
    left.extend(who(x.at("actor")));
    d.line(left, vec![]);
    let words = if x.s("status") == "completed" { x.s("conclusion") } else { x.s("status") }.replace('_', " ");
    let over = took(x.s("run_started_at"), if x.s("status") == "completed" { x.s("updated_at") } else { "" });
    d.line(
        vec![
            grey("Status "),
            b(words),
            grey("    Total duration "),
            b(over),
            grey("    Artifacts "),
            b(files.n("total_count").to_string()),
            grey(format!("    Attempt #{}", x.n("run_attempt"))),
        ],
        vec![],
    );
    d.split();
    d.row(
        format!("/{full}/commit/{}", x.s("head_sha")),
        vec![ic(icon::COMMIT, GREY), b(x.s("head_sha").get(..7).unwrap_or("")), t("  "), c(format!(" {} ", x.s("head_branch")), BLUE).on(dim(BLUE))],
        vec![],
    );
    for p in x.a("pull_requests") {
        d.row(format!("/{full}/pull/{}", p.n("number")), vec![ic(icon::PULL, GREEN), c(format!("#{}", p.n("number")), BLUE)], vec![]);
    }
    d.close();
    let push = r.b("permissions.push");
    run_acts(&mut d, &x, full, push, true);
    d.act('l', "Download log archive", Do::Download { path: format!("{api}/logs"), name: format!("{}-{id}-logs.zip", r.s("name")) });
    d.act('w', "All runs of this workflow", Do::Go(format!("/{full}/actions/workflows/{}", x.n("workflow_id"))));
    for w in wait.unwrap_or_default().as_array().into_iter().flatten().filter(|w| w.b("current_user_can_approve")) {
        let env = w.at("environment");
        let ask = |s: &str, done: &str| {
            Do::Call(
                call("POST", format!("{api}/pending_deployments"), json!({ "environment_ids": [env.n("id")], "state": s, "comment": "" }), done)
                    .ask(format!("{done}: {}?", env.s("name"))),
            )
        };
        d.with(
            vec![act('a', "Approve and deploy", ask("approved", "approved")), act('x', "Reject", ask("rejected", "rejected"))],
            vec![ic(icon::ALERT, YELLOW), b(format!("Review pending: {}", env.s("name")))],
            vec![],
        );
    }
    d.gap();
    d.open(vec![b("Jobs")], vec![grey(format!("{}", jobs.n("total_count")))]);
    for j in jobs.a("jobs") {
        d.between();
        d.row(
            format!("/{full}/actions/runs/{id}/job/{}", j.n("id")),
            vec![state(j.s("status"), j.s("conclusion")), b(j.s("name"))],
            vec![grey(took(j.s("started_at"), j.s("completed_at")))],
        );
        if push && j.s("status") == "completed" {
            d.act_here('r', "Re-run job", Do::Call(call("POST", format!("repos/{full}/actions/jobs/{}/rerun", j.n("id")), Value::Null, "running again")));
        }
        for s in j.a("steps").iter().filter(|s| j.s("conclusion") != "success" || s.s("conclusion") == "failure") {
            d.put(Block::Row {
                left: vec![state(s.s("status"), s.s("conclusion")), grey(s.s("name"))],
                right: vec![grey(took(s.s("started_at"), s.s("completed_at")))],
                indent: 4,
            });
        }
    }
    d.close();
    if !files.a("artifacts").is_empty() {
        d.gap();
        d.open(vec![b("Artifacts")], vec![grey("Produced during runtime")]);
        for f in files.a("artifacts") {
            let get = Do::Download { path: format!("repos/{full}/actions/artifacts/{}/zip", f.n("id")), name: format!("{}.zip", f.s("name")) };
            d.with(
                vec![act('\n', "download", get)],
                vec![ic(icon::PACKAGE, GREY), b(f.s("name")), grey(if f.b("expired") { "  Expired" } else { "" })],
                vec![grey(bytes(f.n("size_in_bytes")))],
            );
            if push {
                d.act_here(
                    'X',
                    "delete",
                    Do::Call(
                        call("DELETE", format!("repos/{full}/actions/artifacts/{}", f.n("id")), Value::Null, "deleted").ask(format!("Delete {}?", f.s("name"))),
                    ),
                );
            }
        }
        d.close();
    }
    if x.s("status") != "completed" {
        d.again = Some(6);
    }
    Ok(d)
}

/// The jobs of a run, beside it.
fn jobs_nav(d: &mut Doc, jobs: &Value, full: &str, id: &str, job: &str) {
    let at = format!("/{full}/actions/runs/{id}");
    d.nav(icon::HOME, "Summary", at.clone(), job.is_empty());
    d.nav_head("Jobs");
    for j in jobs.a("jobs") {
        let n = j.n("id").to_string();
        d.nav(icon::DOT, j.s("name"), format!("{at}/job/{n}"), n == job);
        let s = state(j.s("status"), j.s("conclusion"));
        d.nav.last_mut().expect("just added").icon = s.text.chars().next().zip(s.look.fg);
    }
}

/// A job's log, step by step.
pub fn log(a: &Ask, full: &str, run: &str, job: &str) -> Res<Doc> {
    let api = format!("repos/{full}/actions/jobs/{job}");
    together!(
        r = info(a, full),
        j = a.c.get(&api),
        jobs = maybe(a.c.get(&format!("repos/{full}/actions/runs/{run}/jobs?per_page=100"))),
        text = a.c.raw(&format!("{api}/logs"), "application/vnd.github+json")
    );
    let (r, j) = (r?, j?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Actions");
    d.title = format!("{full} · {}", j.s("name"));
    jobs_nav(&mut d, &jobs.unwrap_or_default(), full, run, job);
    d.nav_quiet = true;
    let over = took(j.s("started_at"), j.s("completed_at"));
    let words = match (j.s("status"), j.s("conclusion")) {
        ("completed", "success") => format!("succeeded {} in {over}", ago(j.s("completed_at"))),
        ("completed", "failure") => format!("failed {} in {over}", ago(j.s("completed_at"))),
        ("completed", w) => format!("{w} {}", ago(j.s("completed_at"))),
        (w, _) => w.replace('_', " "),
    };
    d.line(vec![state(j.s("status"), j.s("conclusion")), b(j.s("name"))], vec![button(format!("{} Download log", icon::DOWNLOAD), "act:d")]);
    d.line(vec![grey(words)], vec![]);
    d.gap();
    d.plain_box();
    if r.b("permissions.push") && j.s("status") == "completed" {
        d.act(
            'R',
            "Re-run job",
            Do::Call(call("POST", format!("{api}/rerun"), Value::Null, "running again").then(Then::Go(format!("/{full}/actions/runs/{run}")))),
        );
    }
    d.act('d', "Download log", Do::Download { path: format!("{api}/logs"), name: format!("{job}.log") });
    for s in j.a("steps") {
        d.free(Block::Row {
            left: vec![state(s.s("status"), s.s("conclusion")), t(s.s("name"))],
            right: vec![grey(took(s.s("started_at"), s.s("completed_at")))],
            indent: 0,
        });
    }
    d.close();
    d.gap();
    let text = match text {
        Ok(t) => t,
        Err(Fail::Miss) => return Err(Fail::Miss),
        Err(e) => {
            d.say(vec![grey(if j.s("status") == "completed" { format!("no log: {e}") } else { "GitHub gives the log when the job is over".into() })]);
            d.again = (j.s("status") != "completed").then_some(6);
            return Ok(d);
        }
    };
    let text = String::from_utf8_lossy(&text);
    let all: Vec<&str> = text.lines().collect();
    let from = all.len().saturating_sub(15_000);
    if from > 0 {
        d.say(vec![grey(format!("the first {from} lines are left out: d downloads all"))]);
    }
    let mut deep = 0;
    for l in &all[from..] {
        // 2026-12-22T20:00:00.0000000Z words
        let l = l.trim_start_matches('\u{feff}');
        let (at, words) = l.split_once(' ').filter(|(t, _)| t.len() > 20 && t.ends_with('Z')).unwrap_or(("", l));
        let clock = grey(format!("{} ", at.get(11..19).unwrap_or("        ")));
        if words.starts_with("##[endgroup]") {
            deep = 0;
            continue;
        }
        let (spans, mark, more) = if let Some(w) = words.strip_prefix("##[group]") {
            (vec![b(format!("▾ {w}"))], true, 2)
        } else if let Some(w) = words.strip_prefix("##[error]") {
            (vec![c(w, RED).bold()], true, deep)
        } else if let Some(w) = words.strip_prefix("##[warning]") {
            (vec![c(w, YELLOW)], false, deep)
        } else if let Some(w) = words.strip_prefix("[command]") {
            (vec![c(w, BLUE)], false, deep)
        } else {
            (code::ansi(words), false, deep)
        };
        d.item(Item { mark, words: spans.iter().map(|s| s.text.as_str()).collect(), ..Item::default() });
        d.put(Block::Raw { gutter: vec![clock], spans, bg: None, indent: if mark && more == 2 { 0 } else { deep } });
        deep = more;
    }
    Ok(d)
}

pub fn caches(a: &Ask, full: &str) -> Res<Doc> {
    together!(
        r = info(a, full),
        flows = maybe(a.c.get(&format!("repos/{full}/actions/workflows?per_page=100"))),
        v = a.c.list(a.next.unwrap_or(&format!("repos/{full}/actions/caches?per_page=100")))
    );
    let (r, (v, next)) = (r?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Actions");
    d.title = format!("{full} · caches");
    flows_nav(&mut d, &flows.unwrap_or_default(), full, "", "caches");
    if a.next.is_none() {
        d.name("Caches", vec![]);
    }
    d.list(a.next.is_none(), vec![b(format!("{} caches", v.n("total_count")))], vec![]);
    for x in v.a("actions_caches") {
        d.between();
        d.with(
            vec![],
            vec![b(x.s("key")), t("  "), c(format!(" {} ", x.s("ref").trim_start_matches("refs/heads/")), BLUE).on(dim(BLUE))],
            vec![grey(format!("{} • Last used {}", bytes(x.n("size_in_bytes")), ago(x.s("last_accessed_at"))))],
        );
        if r.b("permissions.push") {
            d.act_here('X', "delete", Do::Call(call("DELETE", format!("repos/{full}/actions/caches/{}", x.n("id")), Value::Null, "deleted")));
        }
    }
    none(&mut d, "There are no caches here.");
    d.close();
    d.next = next;
    Ok(d)
}

// ---------------------------------------------------------------- releases

pub fn release_form(full: &str, v: &Value) -> Do {
    let new = v.is_null();
    let mut f = vec![
        field("/tag_name", "Tag (created on publish if it is new)", Kind::Line).is(v.s("tag_name")).must(),
        field("/target_commitish", "Target (branch or commit)", Kind::Line).is(v.s("target_commitish")),
        field("/name", "Release title", Kind::Line).is(v.s("name")),
        field("/body", "Describe this release (Markdown; ctrl-e: editor)", Kind::Long).is(v.s("body")),
        field("/draft", "Draft", Kind::Bool).is(v.b("draft").to_string()),
        field("/prerelease", "Set as a pre-release", Kind::Bool).is(v.b("prerelease").to_string()),
        field("/make_latest", "Set as the latest release", pick(&[("true", "yes"), ("false", "no"), ("legacy", "by version number")])).is("true"),
    ];
    f[1].clear = false;
    if new {
        f.push(field("/generate_release_notes", "Generate release notes", Kind::Bool).is("false"));
        return form("New release", f, call("POST", format!("repos/{full}/releases"), json!({}), "released").then(Then::GoTo("html_url")));
    }
    form("Edit the release", f, call("PATCH", format!("repos/{full}/releases/{}", v.n("id")), json!({}), "changed"))
}

fn show(d: &mut Doc, v: &Value, full: &str, push: bool, latest: bool) {
    let tag = v.s("tag_name");
    d.gap();
    let name = if v.s("name").is_empty() { tag } else { v.s("name") };
    d.item(Item { go: Some(format!("/{full}/releases/tag/{}", enc_path(tag))), mark: true, ..Item::default() });
    let mut left = vec![b(name)];
    for (on, w, color) in [(latest, "Latest", GREEN), (v.b("draft"), "Draft", RED), (v.b("prerelease"), "Pre-release", ORANGE)] {
        if on {
            left.extend([t("  "), pill(w, color)]);
        }
    }
    d.put(Block::Open { head: true, color: FAINT });
    d.put(Block::Row { left, right: vec![], indent: 0 });
    let mut by = who(v.at("author"));
    by.push(grey(format!(" released this {}", ago(if v.s("published_at").is_empty() { v.s("created_at") } else { v.s("published_at") }))));
    d.put(Block::Row { left: by, right: vec![ic(icon::TAG, GREY), t(tag).to(format!("/{full}/tree/{}", enc_path(tag)))], indent: 0 });
    d.free(Block::Split);
    if push {
        d.act_here('E', "edit", release_form(full, v));
        d.act_here(
            'u',
            "Attach a file",
            Do::Upload { path: v.s("upload_url").split('{').next().unwrap_or("").into(), repo_file: false, branch: String::new() },
        );
        d.act_here(
            'X',
            "delete",
            Do::Call(
                call("DELETE", format!("repos/{full}/releases/{}", v.n("id")), Value::Null, "deleted")
                    .ask(format!("Delete the release {name}? (its tag stays)")),
            ),
        );
    }
    d.act_here('t', "Browse files at the tag", Do::Go(format!("/{full}/tree/{}", enc_path(tag))));
    d.act_here(
        's',
        "Source code (tar.gz)",
        Do::Download { path: format!("repos/{full}/tarball/{}", enc_path(tag)), name: format!("{}-{tag}.tar.gz", full.split('/').next_back().unwrap_or("")) },
    );
    let own = d.items.len() - 1;
    if !v.s("body").trim().is_empty() {
        body_of(d, v, full, Some(own));
    }
    d.free(Block::Split);
    d.line(vec![b("Assets"), t("  "), count(&(v.a("assets").len() + 1).to_string())], vec![]);
    for f in v.a("assets") {
        d.with(
            vec![act('\n', "download", Do::Download { path: format!("repos/{full}/releases/assets/{}", f.n("id")), name: f.s("name").into() })],
            vec![ic(icon::PACKAGE, GREY), c(f.s("name"), BLUE)],
            vec![grey(format!("{} {}   {}", icon::DOWNLOAD, many(f.n("download_count")), bytes(f.n("size"))))],
        );
        if push {
            d.act_here(
                'X',
                "delete the file",
                Do::Call(call("DELETE", format!("repos/{full}/releases/assets/{}", f.n("id")), Value::Null, "deleted").ask(format!("Delete {}?", f.s("name")))),
            );
        }
    }
    let zip =
        Do::Download { path: format!("repos/{full}/zipball/{}", enc_path(tag)), name: format!("{}-{tag}.zip", full.split('/').next_back().unwrap_or("")) };
    d.with(vec![act('\n', "download", zip)], vec![ic(icon::PACKAGE, GREY), c("Source code (zip)", BLUE)], vec![]);
    let r = talk::reactions(v);
    if !r.is_empty() {
        d.free(Block::Split);
        d.line(r, vec![]);
    }
    d.free(Block::Close);
}

/// Releases and tags are two sides of a page.
fn release_tabs(full: &str) -> Vec<Span> {
    vec![button(format!("{} Releases", icon::TAG), format!("/{full}/releases")), t(" "), grey(" Tags ").to(format!("/{full}/tags"))]
}

pub fn releases(a: &Ask, full: &str) -> Res<Doc> {
    together!(r = info(a, full), v = a.c.list_as(a.next.unwrap_or(&format!("repos/{full}/releases?per_page=15")), FULL));
    let (r, (v, next)) = (r?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Releases");
    let push = r.b("permissions.push");
    if push {
        d.act('n', "Draft a new release", release_form(full, &Value::Null));
    }
    if a.next.is_none() {
        d.line(release_tabs(full), if push { vec![green("Draft a new release", "act:n")] } else { vec![] });
    }
    d.act('t', "Tags", Do::Go(format!("/{full}/tags")));
    let mut latest = a.next.is_none();
    for x in v.as_array().into_iter().flatten() {
        let is = latest && !x.b("draft") && !x.b("prerelease");
        show(&mut d, x, full, push, is);
        latest &= !is;
    }
    none(&mut d, "There aren't any releases here.");
    d.next = next;
    Ok(d)
}

pub fn release(a: &Ask, full: &str, tag: &str) -> Res<Doc> {
    let at = if tag.is_empty() { "latest".to_string() } else { format!("tags/{}", enc_path(tag)) };
    together!(r = info(a, full), v = a.c.list_as(&format!("repos/{full}/releases/{at}"), FULL));
    let r = r?;
    let mut d = Doc::new("");
    frame(&mut d, &r, "Releases");
    d.title = format!("{full} · {tag}");
    match v {
        Ok((v, _)) => show(&mut d, &v, full, r.b("permissions.push"), tag.is_empty()),
        Err(Fail::Http(404, _)) => {
            d.say(vec![grey(format!("There is no release for the tag {tag}."))]);
            d.row(format!("/{full}/tree/{}", enc_path(tag)), vec![c("Browse files at the tag", BLUE)], vec![]);
        }
        Err(e) => return Err(e),
    }
    Ok(d)
}

pub fn deployments(a: &Ask, full: &str) -> Res<Doc> {
    together!(r = info(a, full), v = a.c.list(a.next.unwrap_or(&format!("repos/{full}/deployments?per_page=50"))));
    let (r, (v, next)) = (r?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Insights");
    d.title = format!("{full} · deployments");
    if a.next.is_none() {
        d.name("Deployments", vec![]);
    }
    d.plain_box();
    for x in v.as_array().into_iter().flatten() {
        d.row(
            format!("/{full}/commit/{}", x.s("sha")),
            vec![
                ic(icon::ROCKET, GREEN),
                b(x.s("environment")),
                t("  "),
                c(format!(" {} ", x.s("ref")), BLUE).on(dim(BLUE)),
                grey(format!("  {}", x.s("description"))),
            ],
            vec![grey(format!("{}  {}", x.s("creator.login"), ago(x.s("created_at"))))],
        );
    }
    none(&mut d, "There are no deployments here.");
    d.close();
    d.next = next;
    Ok(d)
}

pub fn packages(a: &Ask, who: &str) -> Res<Doc> {
    let mut d = Doc::new(format!("{who} · Packages"));
    let own = who == &*a.c.me;
    let kind = if a.q("kind").is_empty() { "container" } else { a.q("kind") }.to_string();
    for k in ["container", "npm", "maven", "rubygems", "nuget", "docker"] {
        d.tab(k, a.with("kind", k), "", k == kind);
    }
    let at = |lead: &str| format!("{lead}/packages?package_type={kind}&per_page=100");
    let v = if own {
        a.c.list(&at("user"))
    } else {
        a.c.list(&at(&format!("orgs/{who}"))).or_else(|e| if matches!(e, Fail::Http(404, _)) { a.c.list(&at(&format!("users/{who}"))) } else { Err(e) })
    };
    let (v, _) = v.map_err(|e| {
        if matches!(e, Fail::Http(403, _)) { Fail::Http(403, "the token lacks `read:packages`: run `gh auth refresh -s read:packages`".into()) } else { e }
    })?;
    d.name("Packages", vec![]);
    d.plain_box();
    for x in v.as_array().into_iter().flatten() {
        d.between();
        d.row(
            route_of(x.s("repository.html_url")).unwrap_or_default(),
            vec![ic(icon::PACKAGE, GREY), b(x.s("name")), t("  "), pill(x.s("visibility"), GREY), grey(format!("  {} versions", x.n("version_count")))],
            vec![grey(ago(x.s("updated_at")))],
        );
    }
    none(&mut d, "There are no packages here.");
    d.close();
    Ok(d)
}
