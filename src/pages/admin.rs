//! Settings of a repository and of the account, and security alerts.

use super::repo::{frame, info};
use super::*;

fn severity(s: &str) -> Span {
    let color = match s {
        "critical" | "error" => RED,
        "high" => ORANGE,
        "medium" | "moderate" | "warning" => YELLOW,
        _ => GREY,
    };
    c(format!("{s:<9} "), color)
}

pub fn security(a: &Ask, full: &str, tab: &str) -> Res<Doc> {
    let r = info(a, full)?;
    let mut d = Doc::new("");
    frame(&mut d, &r, "Security");
    d.nav(icon::SHIELD, "Overview", format!("/{full}/security"), tab.is_empty());
    d.nav(icon::LAW, "Policy", format!("/{full}/security/policy"), tab == "policy");
    for (k, i, name) in [
        ("advisories", icon::SHIELD, "Advisories"),
        ("dependabot", icon::PACKAGE, "Dependabot"),
        ("code-scanning", icon::CODE, "Code scanning"),
        ("secret-scanning", icon::KEY, "Secret scanning"),
    ] {
        d.nav(i, name, format!("/{full}/security/{k}"), tab == k);
    }
    if tab == "policy" {
        d.name("Security policy", vec![]);
        // (in the repository, or its owner's for all)
        let owner = full.split('/').next().unwrap_or("");
        for (repo, path) in [
            (full.to_string(), "SECURITY.md"),
            (full.to_string(), ".github/SECURITY.md"),
            (full.to_string(), "docs/SECURITY.md"),
            (format!("{owner}/.github"), "SECURITY.md"),
        ] {
            let v = maybe(a.c.get(&format!("repos/{repo}/contents/{path}")))?;
            if !v.is_null() {
                let dir = path.rsplit_once('/').map_or("", |p| p.0).to_string();
                d.open(vec![b("SECURITY"), grey(".md")], vec![]);
                crate::md::markdown(&mut d, &repo::decode(v.s("content")), &crate::md::Base { repo, branch: "HEAD".into(), dir, ..Default::default() }, None);
                d.close();
                return Ok(d);
            }
        }
        d.say(vec![grey("No security policy detected.")]);
        return Ok(d);
    }
    let at = |s: &str| format!("/{full}/security/{s}");
    if tab.is_empty() {
        d.name("Security overview", vec![]);
        d.plain_box();
        together!(
            dep = maybe(a.c.get(&format!("repos/{full}/dependabot/alerts?state=open&per_page=100"))),
            scan = maybe(a.c.get(&format!("repos/{full}/code-scanning/alerts?state=open&per_page=100"))),
            keys = maybe(a.c.get(&format!("repos/{full}/secret-scanning/alerts?state=open&per_page=100"))),
            adv = maybe(a.c.get(&format!("repos/{full}/security-advisories?per_page=100"))),
        );
        for (name, to, v) in [
            ("Dependabot alerts", "dependabot", dep),
            ("Code scanning alerts", "code-scanning", scan),
            ("Secret scanning alerts", "secret-scanning", keys),
            ("Security advisories", "advisories", adv),
        ] {
            let v = v?;
            let n = v.as_array().map(Vec::len);
            let words = match n {
                None => grey("Disabled, or not visible to you"),
                Some(0) => c(format!("{} None open", icon::CHECK), GREEN),
                Some(n) if to == "advisories" => t(format!("{n} published")),
                Some(n) => c(format!("{n} open"), RED),
            };
            d.between();
            d.row(at(to), vec![b(name)], vec![words]);
        }
        d.close();
        if r.b("permissions.admin") {
            for (k, api, w) in [
                ('v', "vulnerability-alerts", "Dependabot alerts"),
                ('u', "automated-security-fixes", "Dependabot security updates"),
                ('p', "private-vulnerability-reporting", "Private vulnerability reporting"),
            ] {
                let api = format!("repos/{full}/{api}");
                d.act(
                    k,
                    w,
                    Do::Menu(vec![
                        act('o', "Enable", Do::Call(call("PUT", api.clone(), Value::Null, format!("{w}: on")))),
                        act('x', "Disable", Do::Call(call("DELETE", api, Value::Null, format!("{w}: off")).ask(format!("Disable {w}?")))),
                    ]),
                );
            }
        }
        return Ok(d);
    }
    let state = if a.q("state").is_empty() { "open" } else { a.q("state") };
    let api = match tab {
        "dependabot" => "dependabot/alerts",
        "code-scanning" => "code-scanning/alerts",
        "secret-scanning" => "secret-scanning/alerts",
        "advisories" => "security-advisories",
        _ => return Ok(elsewhere(a.route)),
    };
    let ask = if tab == "advisories" { format!("repos/{full}/{api}?per_page=100") } else { format!("repos/{full}/{api}?per_page=100&state={state}") };
    let (v, next) = a.c.list(a.next.unwrap_or(&ask)).map_err(|e| match e {
        Fail::Http(404, _) => Fail::Http(404, "nothing to show: it is disabled for this repository, or not visible to you".into()),
        e => e,
    })?;
    d.act(
        'x',
        if state == "open" { "Closed" } else { "Open" },
        Do::Go(a.with(
            "state",
            match (state, tab) {
                ("open", "dependabot") => "fixed",
                ("open", "secret-scanning") => "resolved",
                ("open", _) => "dismissed",
                _ => "",
            },
        )),
    );
    let from = d.blocks.len();
    for x in v.as_array().into_iter().flatten() {
        let one = format!("repos/{full}/{api}/{}", x.n("number"));
        let close = |state: &str, key: &str, why: &[(&str, &str)]| {
            Do::Menu(why.iter().map(|(k, w)| act(' ', *w, Do::Call(call("PATCH", one.clone(), json!({ "state": state, key: k }), "closed")))).collect())
        };
        match tab {
            "dependabot" => {
                d.row(
                    x.s("security_advisory.references.0.url"),
                    vec![severity(x.s("security_advisory.severity")), b(x.s("dependency.package.name")), t(format!("  {}", x.s("security_advisory.summary")))],
                    vec![grey(ago(x.s("created_at")))],
                );
                let fix = x.s("security_vulnerability.first_patched_version.identifier");
                d.sub(vec![grey(format!(
                    "{}  {}  {}",
                    x.s("dependency.manifest_path"),
                    x.s("security_vulnerability.vulnerable_version_range"),
                    if fix.is_empty() { "No fix available".into() } else { format!("fixed in {fix}") }
                ))]);
                d.act_here(
                    'd',
                    "Dismiss alert",
                    close(
                        "dismissed",
                        "dismissed_reason",
                        &[
                            ("fix_started", "A fix has already been started"),
                            ("inaccurate", "This alert is inaccurate or incorrect"),
                            ("no_bandwidth", "No bandwidth to fix this"),
                            ("not_used", "Vulnerable code is not actually used"),
                            ("tolerable_risk", "Risk is tolerable to this project"),
                        ],
                    ),
                );
            }
            "code-scanning" => {
                let l = x.at("most_recent_instance.location");
                d.row(
                    format!("/{full}/blob/HEAD/{}#L{}", l.s("path"), l.n("start_line")),
                    vec![severity(x.s("rule.severity")), t(x.s("rule.description"))],
                    vec![grey(x.s("tool.name"))],
                );
                d.sub(vec![grey(format!("{}:{}", l.s("path"), l.n("start_line")))]);
                d.act_here(
                    'd',
                    "Dismiss alert",
                    close(
                        "dismissed",
                        "dismissed_reason",
                        &[("false positive", "False positive"), ("won't fix", "Won't fix"), ("used in tests", "Used in tests")],
                    ),
                );
            }
            "secret-scanning" => {
                // (the secret itself is not shown)
                d.row("", vec![severity("critical"), b(x.s("secret_type_display_name"))], vec![grey(ago(x.s("created_at")))]);
                d.act_here(
                    'd',
                    "Dismiss alert",
                    close(
                        "resolved",
                        "resolution",
                        &[("revoked", "Revoked"), ("false_positive", "False positive"), ("used_in_tests", "Used in tests"), ("wont_fix", "Won't fix")],
                    ),
                );
            }
            _ => {
                d.row(
                    "",
                    vec![severity(x.s("severity")), b(x.s("summary")), grey(format!("  {}  {}", x.s("ghsa_id"), x.s("state")))],
                    vec![grey(ago(x.s("updated_at")))],
                );
            }
        }
    }
    let name = match tab {
        "dependabot" => "Dependabot alerts",
        "code-scanning" => "Code scanning",
        "secret-scanning" => "Secret scanning alerts",
        _ => "Security advisories",
    };
    d.section(from, name);
    d.next = next;
    Ok(d)
}

const PAGES: [(&str, &str, char); 11] = [
    ("", "General", icon::GEAR),
    ("access", "Collaborators", icon::PEOPLE),
    ("branches", "Rules", icon::BRANCH),
    ("actions", "Actions", icon::PLAY),
    ("hooks", "Webhooks", icon::HOOK),
    ("environments", "Environments", icon::SERVER),
    ("pages", "Pages", icon::GLOBE),
    ("keys", "Deploy keys", icon::KEY),
    ("secrets", "Secrets", icon::LOCK),
    ("variables", "Variables", icon::LIST),
    ("autolinks", "Autolink references", icon::LINK),
];

pub fn settings(a: &Ask, full: &str, rest: &[&str]) -> Res<Doc> {
    let tab = match rest.first().copied().unwrap_or("") {
        "collaboration" | "collaborators" => "access",
        "rules" => "branches",
        t => t,
    };
    // (rights and names must be the present ones here)
    let r = a.c.get(&format!("repos/{full}"))?;
    let api = format!("repos/{full}");
    let get = |p: &str| a.c.get(&format!("{api}/{p}"));
    let mut d = Doc::new("");
    let body = match tab {
        "" => Value::Null,
        "access" => json!({ "in": get("collaborators?per_page=100")?, "ask": maybe(get("invitations?per_page=100"))? }),
        "branches" => json!({ "rules": maybe(get("rulesets?per_page=100"))?, "old": maybe(get("branches?protected=true&per_page=100"))? }),
        "hooks" => get("hooks?per_page=100")?,
        "keys" => get("keys?per_page=100")?,
        "secrets" => get("actions/secrets?per_page=100")?,
        "variables" => get("actions/variables?per_page=30")?,
        "environments" => maybe(get("environments?per_page=100"))?,
        "pages" => maybe(get("pages"))?,
        "actions" => json!({ "on": get("actions/permissions")?, "flow": maybe(get("actions/permissions/workflow"))? }),
        "autolinks" => maybe(get("autolinks"))?,
        _ => return Ok(elsewhere(a.route)),
    };
    frame(&mut d, &r, "Settings");
    for (k, name, i) in PAGES {
        d.nav(i, name, if k.is_empty() { format!("/{full}/settings") } else { format!("/{full}/settings/{k}") }, k == tab);
    }
    let from = d.blocks.len();
    let remove = |p: String, what: &str| Do::Call(call("DELETE", format!("{api}/{p}"), Value::Null, "removed").ask(format!("Remove {what}?")));
    match tab {
        "" => general(&mut d, &r, full, &api),
        "access" => {
            let roles = pick(&[("pull", "Read"), ("triage", "Triage"), ("push", "Write"), ("maintain", "Maintain"), ("admin", "Admin")]);
            d.act(
                'n',
                "Add people",
                form(
                    "Add people",
                    vec![field("{who}", "Login", Kind::Line).must(), field("/permission", "Role", roles.clone()).is("push")],
                    call("PUT", format!("{api}/collaborators/{{who}}"), json!({}), "invited"),
                ),
            );
            for u in body.a("in") {
                user_row(&mut d, u);
                let who = u.s("login");
                d.act_here(
                    'E',
                    "Change role",
                    form(
                        format!("Role of {who}"),
                        vec![field("/permission", "Role", roles.clone()).is(match u.s("role_name") {
                            "read" => "pull",
                            "write" => "push",
                            x => x,
                        })],
                        call("PUT", format!("{api}/collaborators/{who}"), json!({}), "changed"),
                    ),
                );
                d.act_here('X', "remove", remove(format!("collaborators/{who}"), who));
            }
            for u in body.a("ask") {
                d.with(
                    vec![act('X', "Cancel invite", remove(format!("invitations/{}", u.n("id")), "the invitation"))],
                    vec![b(u.s("invitee.login")), c("  Pending invite", YELLOW), grey(format!("  {}", u.s("permissions")))],
                    vec![grey(ago(u.s("created_at")))],
                );
            }
        }
        "branches" => {
            for x in body.a("rules") {
                d.with(
                    vec![act('X', "delete", remove(format!("rulesets/{}", x.n("id")), x.s("name")))],
                    vec![b(x.s("name")), grey(format!("  {}  {}", x.s("target"), x.s("enforcement")))],
                    vec![],
                );
            }
            for x in body.a("old") {
                let n = x.s("name");
                d.with(
                    vec![act('X', "Delete rule", remove(format!("branches/{}/protection", crate::gh::enc_path(n)), &format!("the protection of {n}")))],
                    vec![c(n, BLUE), grey("  Protected branch")],
                    vec![],
                );
            }
            if body.a("rules").is_empty() && body.a("old").is_empty() {
                d.say(vec![grey("You haven't created any rulesets.")]);
            }
            d.act(
                'n',
                "New branch ruleset",
                form(
                    "New branch ruleset",
                    vec![
                        field("/name", "Name", Kind::Line).is("Protect the default branch").must(),
                        field("{branch}", "Branches (~DEFAULT_BRANCH, ~ALL or refs/heads/…)", Kind::Line).is("~DEFAULT_BRANCH").must(),
                        field(
                            "{rules}",
                            "Rules",
                            Kind::Many(
                                [
                                    ("deletion", "Restrict deletions"),
                                    ("non_fast_forward", "Block force pushes"),
                                    ("required_linear_history", "Require linear history"),
                                    ("required_signatures", "Require signed commits"),
                                    ("pull_request", "Require a pull request before merging"),
                                ]
                                .iter()
                                .map(|(a, b)| (a.to_string(), b.to_string()))
                                .collect(),
                            ),
                        )
                        .is("deletion\nnon_fast_forward"),
                        field("{approvals}", "Required approvals", Kind::Num).is("0"),
                    ],
                    call("RULESET", format!("{api}/rulesets"), json!({ "target": "branch", "enforcement": "active" }), "made"),
                ),
            );
        }
        "hooks" => {
            let fields =
                |v: &Value| {
                    vec![
                        field("/config/url", "Payload URL", Kind::Line).is(v.s("config.url")).must(),
                        field("/config/content_type", "Content type", pick(&[("json", "JSON"), ("form", "form")]))
                            .is(if v.s("config.content_type").is_empty() { "json" } else { v.s("config.content_type") }),
                        field("/config/secret", "Secret (empty: none, or as it was)", Kind::Line),
                        field(
                            "/events",
                            "Which events (space picks)",
                            Kind::Many(
                                ["push", "pull_request", "issues", "issue_comment", "release", "workflow_run", "create", "delete", "fork", "star", "*"]
                                    .iter()
                                    .map(|x| (x.to_string(), x.to_string()))
                                    .collect(),
                            ),
                        )
                        .is(if v.is_null() {
                            "push".into()
                        } else {
                            v.a("events").iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n")
                        }),
                        field("/active", "Active", Kind::Bool).is(if v.is_null() { "true".into() } else { v.b("active").to_string() }),
                    ]
                };
            d.act('n', "Add webhook", form("Add webhook", fields(&Value::Null), call("POST", format!("{api}/hooks"), json!({ "name": "web" }), "made")));
            for h in body.as_array().into_iter().flatten() {
                let code = h.n("last_response.code");
                let one = format!("hooks/{}", h.n("id"));
                d.with(
                    vec![],
                    vec![
                        if (200..300).contains(&code) {
                            ic(icon::CHECK, GREEN)
                        } else if code == 0 {
                            ic(icon::DOT, GREY)
                        } else {
                            ic(icon::X, RED)
                        },
                        b(h.s("config.url")),
                        grey(format!(
                            "  {}{}",
                            h.a("events").iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
                            if h.b("active") { "" } else { "  off" }
                        )),
                    ],
                    vec![],
                );
                d.act_here('E', "edit", form("Edit the webhook", fields(h), call("PATCH", format!("{api}/{one}"), json!({}), "changed")));
                d.act_here('p', "Send a ping", Do::Call(call("POST", format!("{api}/{one}/pings"), Value::Null, "sent")));
                d.act_here('X', "delete", remove(one, "the webhook"));
            }
        }
        "keys" => {
            d.act(
                'n',
                "Add deploy key",
                form(
                    "Add deploy key",
                    vec![
                        field("/title", "Name", Kind::Line).must(),
                        field("/key", "Public key (ssh-ed25519 …)", Kind::Line).must(),
                        field("/read_only", "Read-only", Kind::Bool).is("true"),
                    ],
                    call("POST", format!("{api}/keys"), json!({}), "added"),
                ),
            );
            for k in body.as_array().into_iter().flatten() {
                d.with(
                    vec![act('X', "remove", remove(format!("keys/{}", k.n("id")), k.s("title")))],
                    vec![
                        b(k.s("title")),
                        grey(format!("  {}{}", if k.b("read_only") { "Read-only" } else { "Read/write" }, if k.b("verified") { "" } else { "  Unverified" })),
                    ],
                    vec![grey(format!("Last used {}", if k.s("last_used").is_empty() { "never".into() } else { ago(k.s("last_used")) }))],
                );
            }
        }
        "secrets" => {
            d.say(vec![grey("GitHub never shows a secret again; setting one needs the `gh` command, which seals it")]);
            d.gap();
            d.act(
                'n',
                "New repository secret",
                form(
                    "New repository secret",
                    vec![field("{name}", "Name", Kind::Line).must(), field("{value}", "Value", Kind::Long).must()],
                    call("SECRET", full, json!({}), "set"),
                ),
            );
            for x in body.a("secrets") {
                d.with(
                    vec![act('X', "delete", remove(format!("actions/secrets/{}", x.s("name")), x.s("name")))],
                    vec![b(x.s("name"))],
                    vec![grey(ago(x.s("updated_at")))],
                );
            }
        }
        "variables" => {
            d.act(
                'n',
                "New repository variable",
                form(
                    "New repository variable",
                    vec![field("/name", "Name", Kind::Line).must(), field("/value", "Value", Kind::Long).must()],
                    call("POST", format!("{api}/actions/variables"), json!({}), "made"),
                ),
            );
            for x in body.a("variables") {
                let one = format!("actions/variables/{}", x.s("name"));
                d.with(vec![], vec![b(x.s("name")), t("  "), grey(x.s("value"))], vec![grey(ago(x.s("updated_at")))]);
                d.act_here(
                    'E',
                    "edit",
                    form(
                        format!("Edit {}", x.s("name")),
                        vec![field("/value", "Value", Kind::Long).is(x.s("value")).must()],
                        call("PATCH", format!("{api}/{one}"), json!({}), "changed"),
                    ),
                );
                d.act_here('X', "delete", remove(one, x.s("name")));
            }
        }
        "environments" => {
            d.act(
                'n',
                "New environment",
                form(
                    "New environment",
                    vec![field("{name}", "Name", Kind::Line).must()],
                    call("PUT", format!("{api}/environments/{{name}}"), json!({}), "made"),
                ),
            );
            for x in body.a("environments") {
                d.with(
                    vec![act('X', "delete", remove(format!("environments/{}", enc(x.s("name"))), x.s("name")))],
                    vec![b(x.s("name")), grey(format!("  {} rules", x.a("protection_rules").len()))],
                    vec![grey(ago(x.s("updated_at")))],
                );
            }
        }
        "pages" => {
            let f = vec![
                field("/source/branch", "Branch", Kind::Line).is(if body.is_null() { r.s("default_branch") } else { body.s("source.branch") }).must(),
                field("/source/path", "Folder", pick(&[("/", "/"), ("/docs", "/docs")])).is(if body.s("source.path").is_empty() {
                    "/"
                } else {
                    body.s("source.path")
                }),
            ];
            if body.is_null() {
                d.say(vec![grey("GitHub Pages is currently disabled.")]);
                d.act('n', "Publish a site", form("Pages", f, call("POST", format!("{api}/pages"), json!({}), "on its way")));
            } else {
                d.row(
                    body.s("html_url"),
                    vec![c(body.s("html_url"), BLUE), grey(format!("  {}  from {} {}", body.s("status"), body.s("source.branch"), body.s("source.path")))],
                    vec![],
                );
                let mut f = f;
                f.push(field("/cname", "Custom domain", Kind::Line).is(body.s("cname")));
                f.push(field("/https_enforced", "Enforce HTTPS", Kind::Bool).is(body.b("https_enforced").to_string()));
                d.act('E', "edit", form("Pages", f, call("PUT", format!("{api}/pages"), json!({}), "changed")));
                d.act('B', "Build again", Do::Call(call("POST", format!("{api}/pages/builds"), Value::Null, "building")));
                d.act('X', "Unpublish site", remove("pages".into(), "the site"));
            }
        }
        "actions" => {
            d.say(vec![
                t("Actions permissions: "),
                if body.b("on.enabled") { c("enabled", GREEN) } else { grey("disabled") },
                grey(format!("   allowed: {}", body.s("on.allowed_actions"))),
            ]);
            d.say(vec![t("Workflow permissions: "), t(body.s("flow.default_workflow_permissions"))]);
            d.act(
                'E',
                "edit",
                form(
                    "Actions",
                    vec![
                        field("/enabled", "Enabled", Kind::Bool).is(body.b("on.enabled").to_string()),
                        field(
                            "/allowed_actions",
                            "Allowed",
                            pick(&[("all", "All actions"), ("local_only", "Only this owner's"), ("selected", "Selected actions")]),
                        )
                        .is(body.s("on.allowed_actions")),
                    ],
                    call("PUT", format!("{api}/actions/permissions"), json!({}), "changed"),
                ),
            );
            d.act(
                't',
                "Workflow permissions",
                form(
                    "Workflow permissions",
                    vec![
                        field("/default_workflow_permissions", "Permissions", pick(&[("read", "Read repository contents"), ("write", "Read and write")]))
                            .is(body.s("flow.default_workflow_permissions")),
                        field("/can_approve_pull_request_reviews", "Allow Actions to create and approve pull requests", Kind::Bool)
                            .is(body.b("flow.can_approve_pull_request_reviews").to_string()),
                    ],
                    call("PUT", format!("{api}/actions/permissions/workflow"), json!({}), "changed"),
                ),
            );
        }
        _ => {
            d.act(
                'n',
                "Add autolink reference",
                form(
                    "Add autolink reference",
                    vec![field("/key_prefix", "Prefix (TICKET-)", Kind::Line).must(), field("/url_template", "Target URL with <num>", Kind::Line).must()],
                    call("POST", format!("{api}/autolinks"), json!({}), "made"),
                ),
            );
            for x in body.as_array().into_iter().flatten() {
                d.with(
                    vec![act('X', "delete", remove(format!("autolinks/{}", x.n("id")), x.s("key_prefix")))],
                    vec![b(x.s("key_prefix")), grey(format!("  {}", x.s("url_template")))],
                    vec![],
                );
            }
        }
    }
    if !tab.is_empty() {
        let name = match tab {
            "secrets" => "Actions secrets",
            "variables" => "Actions variables",
            "access" => "Collaborators",
            "pages" => "GitHub Pages",
            "actions" => "Actions permissions",
            "branches" => "Rulesets",
            _ => PAGES.iter().find(|p| p.0 == tab).map_or("", |p| p.1),
        };
        d.section(from, name);
    }
    Ok(d)
}

fn general(d: &mut Doc, r: &Value, full: &str, api: &str) {
    let change = |what: Value, done: &str| call("PATCH", api, what, done);
    let line = |k: &str, w: &str| field(format!("/{k}"), w, Kind::Line).is(r.s(k));
    let on = |k: &str, w: &str| field(format!("/{k}"), w, Kind::Bool).is(r.b(k).to_string());
    let topics = r.a("topics").iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ");
    d.name("General", vec![]);
    d.plain_box();
    for (name, value, what) in [
        (
            "Repository name",
            r.s("name").to_string(),
            form(
                "Rename",
                vec![line("name", "Name").must()],
                change(json!({}), "renamed").ask("Rename it? The old address leads to the new one.").then(Then::GoTo("full_name")),
            ),
        ),
        (
            "Description",
            r.s("description").to_string(),
            form("Description", vec![line("description", "Description"), line("homepage", "Website")], change(json!({}), "changed")),
        ),
        (
            "Topics",
            topics.clone(),
            form(
                "Topics",
                vec![field("{topics}", "Words, spaces between", Kind::Line).is(topics)],
                call("TOPICS", format!("{api}/topics"), json!({}), "changed"),
            ),
        ),
        (
            "Default branch",
            r.s("default_branch").to_string(),
            form(
                "Default branch",
                vec![
                    field("/default_branch", "Branch", Kind::From { path: format!("{api}/branches?per_page=100"), value: "name", words: "name", many: false })
                        .is(r.s("default_branch"))
                        .must(),
                ],
                change(json!({}), "changed"),
            ),
        ),
        (
            "Features",
            [("has_issues", "issues"), ("has_projects", "projects"), ("has_wiki", "wiki")]
                .iter()
                .filter(|x| r.b(x.0))
                .map(|x| x.1)
                .collect::<Vec<_>>()
                .join(", "),
            form(
                "Features",
                vec![
                    on("has_issues", "Issues"),
                    on("has_projects", "Projects"),
                    on("has_wiki", "Wiki"),
                    on("is_template", "Template repository"),
                    on("allow_forking", "Allow forking"),
                ],
                change(json!({}), "changed"),
            ),
        ),
        (
            "Discussions",
            if r.b("has_discussions") { "on" } else { "off" }.into(),
            form(
                "Discussions",
                vec![field("/variables/i/hasDiscussionsEnabled", "Discussions", Kind::Bool).is(r.b("has_discussions").to_string())],
                mutate("updateRepository", "UpdateRepositoryInput", json!({ "repositoryId": r.s("node_id") }), "changed"),
            ),
        ),
        (
            "Pull requests",
            [
                ("allow_merge_commit", "merge"),
                ("allow_squash_merge", "squash"),
                ("allow_rebase_merge", "rebase"),
                ("delete_branch_on_merge", "branches deleted after"),
                ("allow_auto_merge", "auto-merge"),
            ]
            .iter()
            .filter(|x| r.b(x.0))
            .map(|x| x.1)
            .collect::<Vec<_>>()
            .join(", "),
            form(
                "Pull requests",
                vec![
                    on("allow_merge_commit", "Allow merge commits"),
                    on("allow_squash_merge", "Allow squash merging"),
                    on("allow_rebase_merge", "Allow rebase merging"),
                    on("allow_auto_merge", "Allow auto-merge"),
                    on("allow_update_branch", "Always suggest updating pull request branches"),
                    on("delete_branch_on_merge", "Automatically delete head branches"),
                ],
                change(json!({}), "changed"),
            ),
        ),
        (
            "Visibility",
            r.s("visibility").to_string(),
            Do::Menu(
                ["public", "private"]
                    .iter()
                    .filter(|v| **v != r.s("visibility"))
                    .map(|v| {
                        act(
                            v.chars().next().unwrap_or(' ').to_ascii_lowercase(),
                            format!("Change to {v}"),
                            Do::Call(
                                change(json!({ "visibility": v }), &format!("{v} now"))
                                    .ask(format!(
                                        "Make {full} {v}?{}",
                                        if *v == "public" { " Everybody will see its code and history." } else { " Its stars and watchers are lost." }
                                    ))
                                    .type_in(full),
                            ),
                        )
                    })
                    .collect(),
            ),
        ),
    ] {
        d.between();
        d.item(Item { acts: vec![act('\n', "Edit", what)], ..Item::default() });
        d.put(Block::Cells { a: vec![b(name)], b: vec![t(value)], right: vec![button("Edit", "")], share: 28 });
    }
    d.close();
    d.gap();
    d.line(vec![b("Danger Zone")], vec![]);
    d.free(Block::Open { head: false, color: RED });
    d.boxes += 1;
    let gone = r.b("archived");
    d.with(
        vec![act(
            '\n',
            "go on",
            Do::Call(change(json!({ "archived": !gone }), if gone { "unarchived" } else { "archived" }).ask(if gone {
                format!("Unarchive {full}?")
            } else {
                format!("Archive {full}? Nobody can change it then.")
            })),
        )],
        vec![b(if gone { "Unarchive this repository" } else { "Archive this repository" })],
        vec![c(if gone { " Unarchive " } else { " Archive " }, RED).on(BUTTON).to("own:")],
    );
    d.sub(vec![grey(if gone { "Everybody with access can change it again." } else { "Mark this repository as archived and read-only." })]);
    d.between();
    d.with(
        vec![act(
            '\n',
            "go on",
            form(
                "Transfer ownership",
                vec![field("/new_owner", "To (person or organization)", Kind::Line).must()],
                call("POST", format!("{api}/transfer"), json!({}), "asked")
                    .ask(format!("Transfer {full}?"))
                    .type_in(full)
                    .then(Then::Go("/repositories".into())),
            ),
        )],
        vec![b("Transfer ownership")],
        vec![c(" Transfer ", RED).on(BUTTON).to("own:")],
    );
    d.sub(vec![grey("Transfer this repository to another user or to an organization.")]);
    d.between();
    d.with(
        vec![act(
            '\n',
            "go on",
            Do::Call(
                call("DELETE", api, Value::Null, format!("{full} is deleted"))
                    .ask(format!("Delete {full} with its issues, wiki and releases? It cannot be undone here."))
                    .type_in(full)
                    .then(Then::Go("/repositories".into())),
            ),
        )],
        vec![b("Delete this repository")],
        vec![c(" Delete ", RED).on(BUTTON).to("own:")],
    );
    d.sub(vec![grey("Once you delete a repository, there is no going back. Please be certain.")]);
    d.close();
}

// ---------------------------------------------------------------- the account

pub fn account(a: &Ask) -> Res<Doc> {
    let tab = a.path.get(1).cloned().unwrap_or_default();
    let mut d = Doc::new("Settings");
    let pages = [
        ("", "Account", icon::PERSON),
        ("emails", "Emails", icon::MAIL),
        ("keys", "SSH keys", icon::KEY),
        ("gpg_keys", "GPG keys", icon::KEY),
        ("signing", "Signing keys", icon::KEY),
        ("blocked_users", "Blocked users", icon::BLOCKED),
        ("invitations", "Repository invitations", icon::REPO),
        ("installations", "API rate limits", icon::SERVER),
    ];
    for (k, name, i) in pages {
        d.nav(i, name, if k.is_empty() { "/settings".into() } else { format!("/settings/{k}") }, k == tab);
    }
    let from = d.blocks.len();
    let gone = |p: String, what: &str| Do::Call(call("DELETE", p, Value::Null, "removed").ask(format!("Remove {what}?")));
    // the token of the `gh` command seldom has these rights
    let right = |r: Res<Value>, scope: &str| {
        r.map_err(|e| {
            if matches!(e, Fail::Http(403 | 404, _)) { Fail::Http(403, format!("the token lacks `{scope}`: run `gh auth refresh -s {scope}`")) } else { e }
        })
    };
    match tab.as_str() {
        "" | "profile" => {
            let u = a.c.get("user")?;
            d.row(format!("/{}", u.s("login")), vec![b(u.s("login")), grey("  Go to your personal profile (E there edits it)")], vec![]);
            for (n, w) in [
                ("public_repos", "public repositories"),
                ("total_private_repos", "private repositories"),
                ("private_gists", "secret gists"),
                ("collaborators", "collaborators"),
            ] {
                d.say(vec![b(format!("{:>6}", u.n(n))), t(format!("  {w}"))]);
            }
            d.say(vec![grey(format!("plan {}, {} used", u.s("plan.name"), bytes(u.n("disk_usage") * 1024)))]);
            d.gap();
            d.row("/organizations", vec![c("Organizations", BLUE)], vec![]);
        }
        "keys" => {
            let v = right(a.c.get("user/keys?per_page=100"), "admin:public_key")?;
            d.act(
                'n',
                "new key",
                form(
                    "New SSH key",
                    vec![field("/title", "Name", Kind::Line).must(), field("/key", "Public key", Kind::Line).must()],
                    call("POST", "user/keys", json!({}), "added"),
                ),
            );
            for k in v.as_array().into_iter().flatten() {
                d.with(
                    vec![act('X', "remove", gone(format!("user/keys/{}", k.n("id")), k.s("title")))],
                    vec![b(k.s("title")), grey(format!("  {}…", k.s("key").get(..40).unwrap_or("")))],
                    vec![grey(ago(k.s("created_at")))],
                );
            }
        }
        "signing" => {
            let v = right(a.c.get("user/ssh_signing_keys?per_page=100"), "admin:ssh_signing_key")?;
            d.act(
                'n',
                "new key",
                form(
                    "New signing key",
                    vec![field("/title", "Name", Kind::Line).must(), field("/key", "Public key", Kind::Line).must()],
                    call("POST", "user/ssh_signing_keys", json!({}), "added"),
                ),
            );
            for k in v.as_array().into_iter().flatten() {
                d.with(
                    vec![act('X', "remove", gone(format!("user/ssh_signing_keys/{}", k.n("id")), k.s("title")))],
                    vec![b(k.s("title"))],
                    vec![grey(ago(k.s("created_at")))],
                );
            }
        }
        "gpg_keys" => {
            let v = right(a.c.get("user/gpg_keys?per_page=100"), "admin:gpg_key")?;
            d.act(
                'n',
                "new key",
                form(
                    "New GPG key",
                    vec![field("/name", "Name", Kind::Line), field("/armored_public_key", "Public key", Kind::Long).must()],
                    call("POST", "user/gpg_keys", json!({}), "added"),
                ),
            );
            for k in v.as_array().into_iter().flatten() {
                d.with(
                    vec![act('X', "remove", gone(format!("user/gpg_keys/{}", k.n("id")), k.s("key_id")))],
                    vec![b(k.s("key_id")), grey(format!("  {}", k.s("name")))],
                    vec![grey(ago(k.s("created_at")))],
                );
            }
        }
        "emails" => {
            let v = right(a.c.get("user/emails?per_page=100"), "user")?;
            d.act(
                'n',
                "Add email address",
                form("Add email address", vec![field("{email}", "Email address", Kind::Line).must()], call("EMAIL", "user/emails", json!({}), "added")),
            );
            for e in v.as_array().into_iter().flatten() {
                let m = e.s("email");
                d.with(
                    vec![act('X', "remove", Do::Call(call("DELETE", "user/emails", json!({ "emails": [m] }), "removed").ask(format!("Remove {m}?"))))],
                    vec![
                        b(m),
                        if e.b("primary") { c("  Primary", GREEN) } else { t("") },
                        grey(if e.b("verified") { "" } else { "  Unverified" }),
                        grey(format!("  {}", e.s("visibility"))),
                    ],
                    vec![],
                );
            }
        }
        "blocked_users" => {
            let v = right(a.c.get("user/blocks?per_page=100"), "user")?;
            for u in v.as_array().into_iter().flatten() {
                user_row(&mut d, u);
                d.act_here('X', "unblock", Do::Call(call("DELETE", format!("user/blocks/{}", u.s("login")), Value::Null, "unblocked")));
            }
        }
        "invitations" => {
            let v = a.c.get("user/repository_invitations?per_page=100")?;
            for x in v.as_array().into_iter().flatten() {
                let api = format!("user/repository_invitations/{}", x.n("id"));
                d.row(
                    format!("/{}", x.s("repository.full_name")),
                    vec![b(x.s("repository.full_name")), grey(format!("  invited by {}, role: {}", x.s("inviter.login"), x.s("permissions")))],
                    vec![grey(ago(x.s("created_at")))],
                );
                d.act_here('a', "accept", Do::Call(call("PATCH", api.clone(), Value::Null, "accepted")));
                d.act_here('X', "decline", Do::Call(call("DELETE", api, Value::Null, "declined")));
            }
        }
        "installations" => {
            let v = a.c.get("rate_limit")?;
            for (k, x) in v.at("resources").as_object().into_iter().flatten() {
                d.say(vec![
                    b(format!("{k:<28}")),
                    t(format!("{} of {} left", x.n("remaining"), x.n("limit"))),
                    grey(format!("  again in {} min", (x.n("reset") - now()).max(0) / 60)),
                ]);
            }
        }
        _ => return Ok(elsewhere(a.route)),
    }
    d.section(from, pages.iter().find(|p| p.0 == tab).map_or("Account", |p| p.1));
    Ok(d)
}
