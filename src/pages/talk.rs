//! Issues, pull requests, discussions, projects, labels and milestones.

use super::repo::{self, diff, frame, info, owner};
use super::*;
use crate::code;
use crate::md::{Base, body_of, markdown};
use std::collections::HashMap;

/// What a list needs of an issue or a pull request (GraphQL).
pub const ISSUE: &str = "fragment i on SearchResultItem{__typename ...on Issue{number title state stateReason createdAt updatedAt author{login} comments{totalCount} assignees(first:3){nodes{login avatarUrl}} labels(first:8){nodes{name color}} repository{nameWithOwner}} ...on PullRequest{number title state isDraft reviewDecision createdAt updatedAt author{login} comments{totalCount} assignees(first:3){nodes{login avatarUrl}} labels(first:8){nodes{name color}} repository{nameWithOwner} commits(last:1){nodes{commit{statusCheckRollup{state}}}}}}";

pub fn rollup(state: &str) -> Span {
    match state {
        "SUCCESS" => c(format!("  {} ", icon::CHECK), GREEN),
        "FAILURE" | "ERROR" => c(format!("  {} ", icon::X), RED),
        "PENDING" | "EXPECTED" => c(format!("  {} ", icon::DOT), YELLOW),
        _ => t(""),
    }
}

fn mark(v: &Value) -> Span {
    let pr = v.s("__typename") == "PullRequest" || !v.at("pull_request").is_null() || !v.at("isDraft").is_null();
    let state = v.s("state").to_ascii_uppercase();
    let reason = format!("{}{}", v.s("stateReason"), v.s("state_reason")).to_ascii_uppercase();
    match state.as_str() {
        "OPEN" if v.b("isDraft") || v.b("draft") => ic(icon::DRAFT, GREY),
        "OPEN" if pr => ic(icon::PULL, GREEN),
        "OPEN" => ic(icon::ISSUE, GREEN),
        "MERGED" => ic(icon::MERGE, PURPLE),
        "CLOSED" if pr => ic(icon::PULL_CLOSED, RED),
        _ if reason == "NOT_PLANNED" || reason == "DUPLICATE" => ic(icon::SKIP, GREY),
        _ => ic(icon::CLOSED, PURPLE),
    }
}

pub fn issue_row(d: &mut Doc, v: &Value, with_repo: bool) {
    let repo = v.s("repository.nameWithOwner");
    let n = v.n("number");
    let kind = if v.s("__typename") == "PullRequest" { "pull" } else { "issues" };
    let mut left = vec![mark(v)];
    left.extend(title(v.s("title"), ""));
    for l in v.a("labels.nodes") {
        left.extend([t(" "), label(l.s("name"), l.s("color"))]);
    }
    left.push(rollup(v.s("commits.nodes.0.commit.statusCheckRollup.state")));
    let mut right = Vec::new();
    for u in v.a("assignees.nodes") {
        right.extend([mug(&face(u), format!("/{}", u.s("login"))), t(" ")]);
    }
    if v.n("comments.totalCount") > 0 {
        right.push(grey(format!(" {} {}", icon::COMMENT, v.n("comments.totalCount"))));
    }
    d.between();
    d.row(format!("/{repo}/{kind}/{n}"), left, right);
    let at = if with_repo { format!("{repo}#{n}") } else { format!("#{n}") };
    let by = if v.s("author.login").is_empty() { "ghost" } else { v.s("author.login") };
    let words = match v.s("state") {
        "OPEN" => format!("{at} opened {} by {by}", ago(v.s("createdAt"))),
        "MERGED" => format!("{at} by {by} was merged {}", ago(v.s("updatedAt"))),
        _ => format!("{at} by {by} was closed {}", ago(v.s("updatedAt"))),
    };
    let mut more = vec![grey(words)];
    more.push(match v.s("reviewDecision") {
        "APPROVED" => grey(" • Approved"),
        "CHANGES_REQUESTED" => c(" • Changes requested", RED),
        "REVIEW_REQUIRED" => grey(" • Review required"),
        _ => t(""),
    });
    if v.b("isDraft") {
        more.push(grey(" • Draft"));
    }
    d.sub(more);
}

pub fn discussion_row(d: &mut Doc, v: &Value, with_repo: bool) {
    let repo = v.s("repository.nameWithOwner");
    let n = v.n("number");
    let mut left = vec![ic(icon::TALK, if v.b("isAnswered") { GREEN } else { GREY })];
    left.extend(title(v.s("title"), ""));
    let mut right = vec![grey(format!("{} {}", icon::COMMENT, v.n("comments.totalCount")))];
    if v.n("upvoteCount") > 0 {
        right.insert(0, grey(format!("↑ {}   ", v.n("upvoteCount"))));
    }
    d.between();
    d.row(format!("/{repo}/discussions/{n}"), left, right);
    let at = if with_repo { format!("{repo}#{n} ") } else { String::new() };
    let mut more = vec![grey(format!("{at}{} started {} in {}", v.s("author.login"), ago(v.s("createdAt")), v.s("category.name")))];
    if v.b("isAnswered") {
        more.extend([grey(" • "), c(format!("{} Answered", icon::CHECK), GREEN)]);
    }
    d.sub(more);
}

/// An issue search by GitHub's words; `next` is a cursor.
fn find(a: &Ask, q: &str) -> Res<Value> {
    a.c.graphql(
        &format!(
            "query($q:String!,$a:String){{search(type:ISSUE,query:$q,first:50,after:$a){{issueCount pageInfo{{hasNextPage endCursor}} nodes{{...i}}}}}} {ISSUE}"
        ),
        json!({ "q": q, "a": a.next }),
    )
}

fn filter_form(a: &Ask, q: &str) -> Do {
    let path = a.route.split('?').next().unwrap_or("/").to_string();
    Do::Form(Form {
        title: "Filters".into(),
        fields: vec![field("q", "Words and filters (is:open label:bug author:name assignee:name sort:created-asc …)", Kind::Line).is(q).must()],
        call: call("GET", path, Value::Null, ""),
        edit: None,
        goes: true,
    })
}

/// `/issues` and `/pulls`: yours everywhere.
pub fn mine(a: &Ask, kind: &str) -> Res<Doc> {
    let me = &a.c.me;
    let at = if kind == "pr" { "/pulls" } else { "/issues" };
    let mut d = Doc::new(if kind == "pr" { "Pull requests" } else { "Issues" });
    let sub = a.path.get(1).cloned().unwrap_or_default();
    let tab = if a.q("tab").is_empty() {
        if sub == "assigned" {
            "assigned"
        } else if sub == "mentioned" {
            "mentioned"
        } else {
            "created"
        }
    } else {
        a.q("tab")
    }
    .to_string();
    let closed = a.q("closed") == "1";
    let state = if closed { "closed" } else { "open" };
    let mut all = vec![
        ("created", "Created by me", format!("author:{me}")),
        ("assigned", "Assigned to me", format!("assignee:{me}")),
        ("mentioned", "Mentioned", format!("mentions:{me}")),
    ];
    if kind == "pr" {
        all.push(("review-requested", "Review requests", format!("review-requested:{me}")));
        all.push(("reviewed", "Reviewed", format!("reviewed-by:{me}")));
    } else {
        all.push(("repos", "In my repositories", format!("user:{me}")));
    }
    all.push(("involved", "Recent activity", format!("involves:{me}")));
    let own = a.q("q").to_string();
    for (k, name, _) in &all {
        let i = match *k {
            "created" => icon::SMILE,
            "assigned" => icon::PEOPLE,
            "mentioned" => icon::MENTION,
            "review-requested" => icon::EYE,
            "reviewed" => icon::REVIEW,
            "repos" => icon::REPO,
            _ => icon::CLOCK,
        };
        d.nav(i, *name, format!("{at}?tab={k}{}", if closed { "&closed=1" } else { "" }), own.is_empty() && *k == tab);
    }
    let who = all.iter().find(|x| x.0 == tab).map_or("", |x| x.2.as_str());
    let q = if own.is_empty() { format!("is:{state} is:{kind} {who} archived:false sort:updated-desc") } else { format!("is:{kind} {own}") };
    let v = find(a, &q)?;
    d.act('x', if closed { "Open" } else { "Closed" }, Do::Go(a.with("closed", if closed { "" } else { "1" })));
    d.act('f', "Filters", filter_form(a, &q));
    if a.next.is_none() {
        let name = all.iter().find(|x| own.is_empty() && x.0 == tab).map_or("Search results", |x| x.1);
        d.name(name, vec![]);
        d.line(vec![button(format!("{} {q}", icon::SEARCH), "act:f")], vec![]);
        d.gap();
    }
    let n = format!("{} results", many(v.n("search.issueCount")));
    let on = |w: &str, to: &str, on: bool| if on { b(w) } else { grey(w) }.to(a.with("closed", to));
    d.list(a.next.is_none(), vec![on("Open", "", !closed), t("   "), on("Closed", "1", closed)], vec![grey(n)]);
    v.a("search.nodes").iter().for_each(|i| issue_row(&mut d, i, true));
    none(&mut d, "No results matched your search.");
    d.close();
    d.next = cursor(&v, "search");
    Ok(d)
}

/// The issues or pull requests of a repository.
pub fn list(a: &Ask, full: &str, kind: &str) -> Res<Doc> {
    let q = if a.q("q").is_empty() { "is:open sort:created-desc".to_string() } else { a.q("q").to_string() };
    let kind = if q.contains("is:pr") { "pr" } else { kind };
    let ask = format!("repo:{full} is:{kind} {}", q.replace(&format!("is:{kind}"), ""));
    let other = |s: &str| ask.replace("is:open", "").replace("is:closed", "").replace("is:merged", "") + s;
    let (now_open, now_closed) = (other(" is:open"), other(" is:closed"));
    together!(
        r = info(a, full),
        v = find(a, &ask),
        n = a.c.graphql(
            "query($a:String!,$b:String!,$o:String!,$r:String!){o:search(type:ISSUE,query:$a){issueCount} c:search(type:ISSUE,query:$b){issueCount} repository(owner:$o,name:$r){pinnedIssues(first:3){nodes{issue{number title state stateReason createdAt updatedAt author{login} comments{totalCount} repository{nameWithOwner}}}}}}",
            {
                let mut v = owner(full);
                (v["a"], v["b"]) = (json!(now_open), json!(now_closed));
                v
            }
        ),
    );
    let (r, v, n) = (r?, v?, n?);
    let mut d = Doc::new("");
    frame(&mut d, &r, if kind == "pr" { "Pull requests" } else { "Issues" });
    let turn = |s: &str| a.with("q", &format!("{s} {}", q.replace("is:open", "").replace("is:closed", "").replace("is:merged", "").trim()));
    let pr = kind == "pr";
    let down = icon::DOWN;
    d.act('f', "Filters", filter_form(a, &q));
    let bare: String = q.split_whitespace().filter(|w| !w.starts_with("sort:")).collect::<Vec<_>>().join(" ");
    // (what is picked goes where the {} is; the rest of the words stay)
    let add = |title: &str, path: String, value: &'static str, key: &str| {
        let mark = "PICKED";
        let words = split_words(&q).into_iter().filter(|w| !w.starts_with(&format!("{key}:"))).collect::<Vec<_>>().join(" ");
        repo::choose(title, format!("repos/{full}/{path}"), value, value, a.with("q", &format!("{words} {key}:\"{mark}\"")).replace(mark, "{}"))
    };
    d.act('A', "Author", add("Author", "contributors?per_page=100".into(), "login", "author"));
    d.act('L', "Labels", add("Label", "labels?per_page=100".into(), "name", "label"));
    d.act('T', "Milestones", add("Milestone", "milestones?per_page=100&state=all".into(), "title", "milestone"));
    d.act('W', "Assignees", add("Assignee", "assignees?per_page=100".into(), "login", "assignee"));
    let order = [
        ("created-desc", "Newest"),
        ("created-asc", "Oldest"),
        ("comments-desc", "Most commented"),
        ("comments-asc", "Least commented"),
        ("updated-desc", "Recently updated"),
        ("updated-asc", "Least recently updated"),
        ("reactions-+1-desc", "Most 👍"),
    ];
    d.act('O', "Sort", Do::Menu(order.iter().map(|(k, w)| act(' ', *w, Do::Go(a.with("q", &format!("{bare} sort:{k}"))))).collect()));
    if pr {
        d.act('n', "New pull request", new_pull(full, r.s("default_branch"), ""));
    } else {
        d.act('n', "New issue", Do::Go(format!("/{full}/issues/new")));
    }
    d.act('B', "Manage labels", Do::Go(format!("/{full}/labels")));
    d.act('M', "Manage milestones", Do::Go(format!("/{full}/milestones")));
    if a.next.is_none() {
        let pins = n.a("repository.pinnedIssues.nodes");
        if !pr && !pins.is_empty() && a.q("q").is_empty() {
            d.open(vec![ic(icon::PIN, GREY), b("Pinned issues")], vec![]);
            pins.iter().for_each(|p| issue_row(&mut d, p.at("issue"), false));
            d.close();
            d.gap();
        }
        d.line(
            vec![button(format!("{} is:{} {q}", icon::SEARCH, if pr { "pr" } else { "issue" }), "act:f")],
            vec![
                button(format!("{} Labels", icon::TAG), format!("/{full}/labels")),
                t(" "),
                button(format!("{} Milestones", icon::STONE), format!("/{full}/milestones")),
                t(" "),
                green(if pr { "New pull request" } else { "New issue" }, "act:n"),
            ],
        );
        if q != "is:open sort:created-desc" {
            d.line(
                vec![
                    grey(format!("{} Clear current search query, filters, and sorts", icon::X)).to(format!("/{full}/{}", if pr { "pulls" } else { "issues" })),
                ],
                vec![],
            );
        }
        d.gap();
    }
    let on = |s: String, to: &str| if q.contains(to) { b(s) } else { grey(s) }.to(turn(to));
    let pick = |w: &str, k: char| grey(format!("  {w} {down} ")).to(format!("act:{k}"));
    d.list(
        a.next.is_none(),
        vec![
            on(format!("{} {} Open", if pr { icon::PULL } else { icon::ISSUE }, many(n.n("o.issueCount"))), "is:open"),
            t("   "),
            on(format!("{} {} Closed", icon::CHECK, many(n.n("c.issueCount"))), "is:closed"),
        ],
        vec![pick("Author", 'A'), pick("Label", 'L'), pick("Milestones", 'T'), pick("Assignee", 'W'), pick("Sort", 'O')],
    );
    for i in v.a("search.nodes") {
        issue_row(&mut d, i, false);
        if r.b("permissions.triage") || r.b("permissions.push") {
            let api = format!("repos/{full}/issues/{}", i.n("number"));
            let open = i.s("state") == "OPEN";
            d.act_here(
                'x',
                if open { "Close" } else { "Reopen" },
                Do::Call(call("PATCH", api.clone(), json!({ "state": if open { "closed" } else { "open" } }), if open { "closed" } else { "reopened" })),
            );
            let have: Vec<&str> = i.a("labels.nodes").iter().map(|l| l.s("name")).collect();
            d.act_here('l', "Labels", labels_form(full, &api, &have));
        }
    }
    if v.a("search.nodes").is_empty() {
        d.say(vec![b("No results")]);
        d.say(vec![grey("Try adjusting your search filters.")]);
    }
    d.close();
    d.next = cursor(&v, "search");
    Ok(d)
}

/// Words of a search; "quoted ones" stay whole.
fn split_words(q: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    for ch in q.chars() {
        quoted ^= ch == '"';
        if ch == ' ' && !quoted {
            out.push(String::new());
        } else if let Some(w) = out.last_mut() {
            w.push(ch);
        }
    }
    out.retain(|w| !w.is_empty());
    out
}

fn labels_form(full: &str, api: &str, have: &[&str]) -> Do {
    form(
        "Labels",
        vec![
            field(
                "/labels",
                "Labels (space picks)",
                Kind::From { path: format!("repos/{full}/labels?per_page=100"), value: "name", words: "name", many: true },
            )
            .is(have.join("\n")),
        ],
        call("PUT", format!("{api}/labels"), json!({}), "labels set"),
    )
}

/// The new issue page: the repository's templates, or a plain one.
pub fn new_issue(a: &Ask, full: &str) -> Res<Doc> {
    together!(
        r = info(a, full),
        v = a.c.graphql(
            "query($o:String!,$r:String!){repository(owner:$o,name:$r){issueTemplates{name title about body} contactLinks{name about url}}}",
            owner(full)
        ),
    );
    let (r, v) = (r?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Issues");
    d.title = format!("{full} · new issue");
    let triage = r.b("permissions.triage") || r.b("permissions.push");
    let make = |title: &str, body: &str| {
        let mut f = vec![field("/title", "Title", Kind::Line).is(title).must(), field("/body", "Description (Markdown; ctrl-e: editor)", Kind::Long).is(body)];
        if triage {
            f.push(field("/labels", "Labels", Kind::From { path: format!("repos/{full}/labels?per_page=100"), value: "name", words: "name", many: true }));
            f.push(field(
                "/assignees",
                "Assignees",
                Kind::From { path: format!("repos/{full}/assignees?per_page=100"), value: "login", words: "login", many: true },
            ));
            f.push(field(
                "/milestone",
                "Milestone",
                Kind::From { path: format!("repos/{full}/milestones?per_page=100"), value: "number", words: "title", many: false },
            ));
        }
        form(format!("New issue in {full}"), f, call("POST", format!("repos/{full}/issues"), json!({}), "opened").then(Then::GoTo("html_url")))
    };
    d.name("Create new issue", vec![]);
    d.plain_box();
    let title = a.q("title");
    let go = || vec![ic(icon::ARROW, GREY)];
    for x in v.a("repository.issueTemplates") {
        d.between();
        d.with(vec![act('\n', "Create", make(x.s("title"), x.s("body")))], vec![b(x.s("name"))], go());
        d.sub(vec![grey(x.s("about"))]);
    }
    for x in v.a("repository.contactLinks") {
        d.between();
        d.row(x.s("url"), vec![b(x.s("name"))], vec![ic(icon::GLOBE, GREY)]);
        d.sub(vec![grey(x.s("about"))]);
    }
    d.between();
    d.with(vec![act('\n', "Create", make(title, a.q("body")))], vec![b("Blank issue")], go());
    d.sub(vec![grey("Create a new issue from scratch")]);
    d.close();
    Ok(d)
}

pub fn new_pull(full: &str, base: &str, head: &str) -> Do {
    form(
        format!("New pull request in {full}"),
        vec![
            field("/base", "base", Kind::Line).is(base).must(),
            field("/head", "compare (a branch, or owner:branch)", Kind::Line).is(head).must(),
            field("/title", "Title", Kind::Line).must(),
            field("/body", "Description (Markdown; ctrl-e: editor)", Kind::Long),
            field("/draft", "Draft", Kind::Bool).is("false"),
            field("/maintainer_can_modify", "Allow edits by maintainers", Kind::Bool).is("true"),
        ],
        call("POST", format!("repos/{full}/pulls"), json!({}), "opened").then(Then::GoTo("html_url")),
    )
}

// ---------------------------------------------------------------- comments

const FACES: [(&str, &str, &str, &str); 8] = [
    ("+1", "👍", "THUMBS_UP", "good"),
    ("-1", "👎", "THUMBS_DOWN", "bad"),
    ("laugh", "😄", "LAUGH", "laugh"),
    ("hooray", "🎉", "HOORAY", "hooray"),
    ("confused", "😕", "CONFUSED", "confused"),
    ("heart", "❤️", "HEART", "heart"),
    ("rocket", "🚀", "ROCKET", "rocket"),
    ("eyes", "👀", "EYES", "eyes"),
];

fn react(id: &str) -> Do {
    let one = |name: &str, x: &(&str, &str, &str, &str), done: &str| {
        Do::Call(mutate(name, if name == "addReaction" { "AddReactionInput" } else { "RemoveReactionInput" }, json!({ "subjectId": id, "content": x.2 }), done))
    };
    let mut m: Vec<Act> =
        FACES.iter().enumerate().map(|(i, x)| act(char::from(b'1' + i as u8), format!("{} {}", x.1, x.3), one("addReaction", x, x.1))).collect();
    m.push(act(
        '-',
        "Remove a reaction",
        Do::Menu(
            FACES.iter().enumerate().map(|(i, x)| act(char::from(b'1' + i as u8), format!("{} {}", x.1, x.3), one("removeReaction", x, "removed"))).collect(),
        ),
    ));
    Do::Menu(m)
}

pub fn reactions(v: &Value) -> Vec<Span> {
    let r = v.at("reactions");
    let mut out = Vec::new();
    let chip = |s: String, mine: bool| if mine { c(s, BLUE).on(dim(BLUE)) } else { c(s, WHITE).on(BUTTON) };
    for x in FACES {
        if r.n(x.0) > 0 {
            out.extend([chip(format!(" {} {} ", x.1, r.n(x.0)), false), t(" ")]);
        }
    }
    for g in v.a("reactionGroups").iter().filter(|g| g.n("reactors.totalCount") > 0) {
        if let Some(x) = FACES.iter().find(|x| x.2 == g.s("content")) {
            out.extend([chip(format!(" {} {} ", x.1, g.n("reactors.totalCount")), g.b("viewerHasReacted")), t(" ")]);
        }
    }
    out
}

fn quote(body: &str) -> String {
    body.lines().map(|l| format!("> {l}\n")).collect::<String>() + "\n"
}

/// One comment: who, when, its text; `api` is where it is edited.
/// Returns its item, for what belongs under it.
pub fn comment(d: &mut Doc, v: &Value, full: &str, api: &str, a: &Ask, push: bool) -> usize {
    let i = comment_open(d, v, full, api, a, push);
    d.free(Block::Close);
    i
}

/// The same, its box not closed yet: answers go into it.
fn comment_open(d: &mut Doc, v: &Value, full: &str, api: &str, a: &Ask, push: bool) -> usize {
    let user = if v.at("user").is_null() { v.at("author") } else { v.at("user") };
    let login = if user.s("login").is_empty() { "ghost" } else { user.s("login") };
    let role = format!("{}{}", v.s("author_association"), v.s("authorAssociation"));
    let when = format!("{}{}", v.s("created_at"), v.s("createdAt"));
    let edited = !v.s("updated_at").is_empty() && v.s("updated_at") != v.s("created_at");
    let mut name = who(user);
    name.push(grey(format!(" commented {}{}", ago(&when), if edited { " • edited" } else { "" })));
    let mut pills = Vec::new();
    if user.s("type") == "Bot" || user.s("__typename") == "Bot" {
        pills.extend([pill("bot", GREY), t(" ")]);
    }
    if !matches!(role.as_str(), "" | "NONE") {
        let mut w = role.to_lowercase().replace('_', " ");
        w[..1].make_ascii_uppercase();
        pills.push(pill(&w, GREY));
    }
    let web_url = format!("{}{}", v.s("html_url"), v.s("url").strip_prefix("https://github.com").map_or("", |_| v.s("url")));
    let mut acts = vec![];
    let id = if v.s("node_id").is_empty() { v.s("id") } else { v.s("node_id") };
    acts.push(act('e', "Add a reaction", react(id)));
    if &*a.c.me == login || push {
        if api == "graphql" {
            acts.push(act(
                'E',
                "Edit",
                form(
                    "Edit the comment",
                    vec![field("/variables/i/body", "Text", Kind::Long).is(v.s("body")).must()],
                    mutate("updateDiscussionComment", "UpdateDiscussionCommentInput", json!({ "commentId": id }), "changed"),
                ),
            ));
            acts.push(act(
                'X',
                "Delete",
                Do::Call(mutate("deleteDiscussionComment", "DeleteDiscussionCommentInput", json!({ "id": id }), "deleted").ask("Delete this comment?")),
            ));
        } else {
            acts.push(act(
                'E',
                "Edit",
                form(
                    "Edit the comment",
                    vec![field("/body", "Text", Kind::Long).is(v.s("body")).must()],
                    call(if api.contains("/reviews/") { "PUT" } else { "PATCH" }, api, json!({}), "changed"),
                ),
            ));
            // (an issue's own text cannot go without the issue)
            if api.contains("/comments/") {
                acts.push(act('X', "Delete", Do::Call(call("DELETE", api, Value::Null, "deleted").ask("Delete this comment?"))));
            }
        }
    }
    acts.push(act('Y', "Copy Markdown", Do::Copy(v.s("body").into())));
    acts.push(act('u', format!("go to {login}"), Do::Go(format!("/{login}"))));
    if push && !id.is_empty() && login != &*a.c.me {
        acts.push(act(
            'H',
            "Hide",
            Do::Menu(
                [
                    ("OUTDATED", "outdated"),
                    ("OFF_TOPIC", "off topic"),
                    ("RESOLVED", "resolved"),
                    ("SPAM", "spam"),
                    ("ABUSE", "abuse"),
                    ("DUPLICATE", "duplicate"),
                ]
                .iter()
                .map(|(k, w)| act(' ', *w, Do::Call(mutate("minimizeComment", "MinimizeCommentInput", json!({ "subjectId": id, "classifier": k }), "hidden"))))
                .collect(),
            ),
        ));
    }
    let anchor = web_url.split('#').nth(1).unwrap_or("").to_string();
    d.gap();
    // Enter copies nothing and goes nowhere by itself: the comment's own address
    d.item(Item { go: None, acts, anchor, mark: true, words: web_url });
    let item = d.items.len() - 1;
    d.put(Block::Open { head: true, color: FAINT });
    d.put(Block::Row { left: name, right: pills, indent: 0 });
    d.free(Block::Split);
    if v.b("isMinimized") {
        d.put(Block::Row { left: vec![grey(format!("This comment was marked as {}.", v.s("minimizedReason").to_lowercase()))], right: vec![], indent: 0 });
        return item;
    }
    if v.s("body").trim().is_empty() {
        d.put(Block::Row { left: vec![grey("No description provided.")], right: vec![], indent: 0 });
    }
    if v.at("body_html").is_null() && !v.at("bodyHTML").is_null() {
        let base = Base { html: v.s("bodyHTML").into(), ..Base::of(full) };
        markdown(d, v.s("body"), &base, Some(item));
    } else {
        body_of(d, v, full, Some(item));
    }
    let r = reactions(v);
    if !r.is_empty() {
        d.blocks.push((Block::Gap, None));
        d.blocks.push((Block::Row { left: r, right: vec![], indent: 0 }, Some(item)));
    }
    item
}

/// Checks of a commit: a line for each, or one for all when `short`.
pub fn checks(d: &mut Doc, v: &Value, full: &str, short: bool) {
    let runs = v.a("check_runs");
    if runs.is_empty() {
        return;
    }
    let bad = runs.iter().filter(|r| matches!(r.s("conclusion"), "failure" | "timed_out" | "cancelled" | "action_required")).count();
    let wait = runs.iter().filter(|r| r.s("status") != "completed").count();
    let (i, m, color) = if bad > 0 {
        (icon::X, format!("{bad} of {} checks were not successful", runs.len()), RED)
    } else if wait > 0 {
        (icon::DOT, format!("{wait} of {} checks haven't completed yet", runs.len()), YELLOW)
    } else {
        (icon::CHECK, format!("All {} checks have passed", runs.len()), GREEN)
    };
    d.gap();
    d.open(vec![ic(i, color), b(m)], vec![]);
    for r in runs {
        if short && bad > 0 && r.s("conclusion") != "failure" {
            continue;
        }
        if short && bad == 0 && runs.len() > 6 {
            d.say(vec![grey(format!("{} successful checks", runs.len() - wait))]);
            break;
        }
        let go = route_of(r.s("html_url")).or_else(|| route_of(r.s("details_url"))).unwrap_or_else(|| r.s("details_url").to_string());
        let go = if go.contains("/runs/") && !go.contains("/actions/") {
            format!("/{full}/actions/runs/{}/job/{}", go.rsplit('/').next().unwrap_or(""), r.n("id"))
        } else {
            go
        };
        d.row(go, vec![super::actions::state(r.s("status"), r.s("conclusion")), t(r.s("name"))], vec![grey(took(r.s("started_at"), r.s("completed_at")))]);
        if !r.s("output.title").is_empty() {
            d.sub(vec![grey(r.s("output.title"))]);
        }
    }
    d.close();
}

// ---------------------------------------------------------------- one issue

/// What both kinds have: labels, people, milestone, lock and the like.
fn common_acts(d: &mut Doc, v: &Value, full: &str, r: &Value, me: &str) {
    let api = format!("repos/{full}/issues/{}", v.n("number"));
    let write = r.b("permissions.triage") || r.b("permissions.push");
    d.act(
        'c',
        "Comment",
        form(
            format!("Comment on #{}", v.n("number")),
            vec![field("/body", "Text (Markdown; ctrl-e: editor)", Kind::Long).must()],
            call("POST", format!("{api}/comments"), json!({}), "sent"),
        ),
    );
    if write || v.s("user.login") == me {
        d.act(
            'E',
            "Edit",
            form(
                format!("Edit #{}", v.n("number")),
                vec![field("/title", "Title", Kind::Line).is(v.s("title")).must(), field("/body", "Text", Kind::Long).is(v.s("body"))],
                call("PATCH", api.clone(), json!({}), "changed"),
            ),
        );
    }
    if write {
        let have: Vec<&str> = v.a("labels").iter().map(|l| l.s("name")).collect();
        d.act('l', "Labels", labels_form(full, &api, &have));
        let who: Vec<&str> = v.a("assignees").iter().map(|l| l.s("login")).collect();
        d.act(
            'a',
            "Assignees",
            form(
                "Assignees",
                vec![
                    field(
                        "/assignees",
                        "People (space picks)",
                        Kind::From { path: format!("repos/{full}/assignees?per_page=100"), value: "login", words: "login", many: true },
                    )
                    .is(who.join("\n")),
                ],
                call("PATCH", api.clone(), json!({}), "assigned"),
            ),
        );
        d.act(
            'M',
            "Milestone",
            form(
                "Milestone",
                vec![
                    field(
                        "/milestone",
                        "Milestone",
                        Kind::From { path: format!("repos/{full}/milestones?per_page=100"), value: "number", words: "title", many: false },
                    )
                    .is(if v.at("milestone").is_null() { String::new() } else { v.n("milestone.number").to_string() }),
                ],
                call("PATCH", api.clone(), json!({ "milestone": null }), "milestone set"),
            ),
        );
        if v.b("locked") {
            d.act('K', "Unlock conversation", Do::Call(call("DELETE", format!("{api}/lock"), Value::Null, "unlocked")));
        } else {
            d.act(
                'K',
                "Lock conversation",
                Do::Menu(
                    [("off-topic", "off topic"), ("too heated", "too heated"), ("resolved", "resolved"), ("spam", "spam")]
                        .iter()
                        .map(|(k, w)| act(' ', *w, Do::Call(call("PUT", format!("{api}/lock"), json!({ "lock_reason": k }), "locked"))))
                        .collect(),
                ),
            );
        }
    }
    let id = v.s("node_id");
    d.act(
        'I',
        "Notifications",
        Do::Menu(vec![
            act(
                's',
                "Subscribe",
                Do::Call(mutate("updateSubscription", "UpdateSubscriptionInput", json!({ "subscribableId": id, "state": "SUBSCRIBED" }), "subscribed")),
            ),
            act(
                'u',
                "Unsubscribe",
                Do::Call(mutate("updateSubscription", "UpdateSubscriptionInput", json!({ "subscribableId": id, "state": "UNSUBSCRIBED" }), "unsubscribed")),
            ),
            act(
                'i',
                "Ignore",
                Do::Call(mutate("updateSubscription", "UpdateSubscriptionInput", json!({ "subscribableId": id, "state": "IGNORED" }), "ignored")),
            ),
        ]),
    );
}

/// The state as the web's pill: white on its colour.
fn badge(i: char, w: &str, color: Rgb) -> Span {
    c(format!(" {i} {w} "), [255, 255, 255]).bold().on(color)
}
const SOLID: [Rgb; 4] = [[35, 134, 54], [137, 87, 229], [218, 54, 51], [101, 108, 118]];

/// The title and its state; `words` say who and when.
fn top(d: &mut Doc, v: &Value, state: Span, mut words: Vec<Span>, back: (&str, String), buttons: Vec<Span>) {
    let back = vec![grey(format!("{} {}", icon::LEFT, back.0)).to(back.1)];
    let mut name = title(v.s("title"), "");
    name.push(grey(format!(" #{}", v.n("number"))));
    if !buttons.is_empty() {
        d.line(back, buttons);
    }
    d.say(name);
    d.gap();
    let mut s = vec![state, t("  ")];
    s.append(&mut words);
    if v.b("locked") {
        s.push(c(format!("  {} locked", icon::LOCK), YELLOW));
    }
    d.say(s);
    d.free(Block::Rule);
}

/// What stands beside an issue or a pull request; `x` is what only GraphQL has.
fn aside(d: &mut Doc, v: &Value, x: &Value, full: &str, write: bool) {
    d.aside = true;
    let gear = |k: char| if write { vec![ic(icon::GEAR, GREY).to(format!("act:{k}"))] } else { vec![] };
    let person = |d: &mut Doc, u: &Value, right: Vec<Span>| d.row(format!("/{}", u.s("login")), who(u), right);
    let pull = !x.at("latestReviews").is_null();
    if pull {
        d.part("Reviewers", if v.s("state") == "open" { gear('R') } else { vec![] });
        let done = x.a("latestReviews.nodes");
        for w in done {
            let state = match w.s("state") {
                "APPROVED" => ic(icon::CHECK, GREEN),
                "CHANGES_REQUESTED" => ic(icon::DIFF, RED),
                _ => ic(icon::COMMENT, GREY),
            };
            person(d, w.at("author"), vec![state]);
        }
        let asked = v.a("requested_reviewers");
        asked.iter().for_each(|u| person(d, u, vec![ic(icon::DOT, YELLOW)]));
        for u in v.a("requested_teams") {
            d.row(route_of(u.s("html_url")).unwrap_or_default(), vec![ic(icon::PEOPLE, GREY), b(u.s("name"))], vec![ic(icon::DOT, YELLOW)]);
        }
        if done.is_empty() && asked.is_empty() && v.a("requested_teams").is_empty() {
            d.line(vec![grey("No reviews")], vec![]);
        }
    }
    d.part("Assignees", gear('a'));
    v.a("assignees").iter().for_each(|u| person(d, u, vec![]));
    if v.a("assignees").is_empty() {
        d.line(vec![grey("No one assigned")], vec![]);
    }
    d.part("Labels", gear('l'));
    for l in v.a("labels") {
        d.row(format!("/{full}/labels/{}", enc(l.s("name"))), vec![label(l.s("name"), l.s("color"))], vec![]);
    }
    if v.a("labels").is_empty() {
        d.line(vec![grey("None yet")], vec![]);
    }
    if !x.s("issueType.name").is_empty() {
        d.part("Type", vec![]);
        d.line(vec![pill(x.s("issueType.name"), BLUE)], vec![]);
    }
    d.part("Milestone", gear('M'));
    if v.at("milestone").is_null() {
        d.line(vec![grey("No milestone")], vec![]);
    } else {
        let m = v.at("milestone");
        let (o, cl) = (m.n("open_issues"), m.n("closed_issues"));
        d.row(format!("/{full}/milestone/{}", m.n("number")), vec![ic(icon::STONE, GREY), b(m.s("title"))], vec![]);
        d.line(progress(cl, o + cl, 28), vec![]);
    }
    if !x.at("parent").is_null() {
        d.part("Relationships", vec![]);
        let p = x.at("parent");
        d.line(vec![grey("Parent issue")], vec![]);
        d.row(format!("/{}/issues/{}", p.s("repository.nameWithOwner"), p.n("number")), vec![mark(p), t(p.s("title"))], vec![]);
    }
    d.part("Development", if pull { vec![] } else { gear('b') });
    let links = if pull { x.a("closingIssuesReferences.nodes") } else { x.a("closedByPullRequestsReferences.nodes") };
    if links.is_empty() {
        d.line(vec![grey("No linked issues or pull requests")], vec![]);
    } else if pull {
        d.line(vec![grey("Successfully merging this closes")], vec![]);
    }
    for l in links {
        let (repo, kind) = (l.s("repository.nameWithOwner"), if pull { "issues" } else { "pull" });
        d.row(format!("/{repo}/{kind}/{}", l.n("number")), vec![mark(l), t(l.s("title"))], vec![grey(format!("#{}", l.n("number")))]);
    }
    d.part("Notifications", vec![]);
    let on = x.s("viewerSubscription") == "SUBSCRIBED";
    d.line(vec![button(format!("{} {}", icon::BELL, if on { "Unsubscribe" } else { "Subscribe" }), "act:I")], vec![]);
    let people = x.a("participants.nodes");
    if !people.is_empty() {
        d.part(&plural(x.n("participants.totalCount"), "participant"), vec![]);
        let menu = people.iter().map(|u| act(' ', u.s("login"), Do::Go(format!("/{}", u.s("login"))))).collect();
        d.item(Item { acts: vec![act('\n', "Participants", Do::Menu(menu))], ..Item::default() });
        for some in people.chunks(9) {
            d.put(Block::Row { left: some.iter().flat_map(|u| [mug(&face(u), format!("/{}", u.s("login"))), t(" ")]).collect(), right: vec![], indent: 0 });
        }
    }
    d.aside = false;
}

/// How much is done, as a bar of `w` columns.
fn progress(done: i64, all: i64, w: usize) -> Vec<Span> {
    let n = if all > 0 { (done as usize * w) / all as usize } else { 0 };
    vec![c("━".repeat(n), GREEN), c("━".repeat(w - n), FAINT)]
}

/// The box to write in, at the end of a conversation.
fn write_box(d: &mut Doc, close: &str) {
    d.gap();
    d.open(vec![b("Add a comment")], vec![]);
    d.line(vec![grey("Use Markdown to format your comment")], vec![]);
    d.gap();
    let mut left = vec![];
    if !close.is_empty() {
        left.extend([button(close, "act:x"), t(" ")]);
    }
    left.push(green("Comment", "act:c"));
    d.line(vec![], left);
    d.close();
}

const ISSUE_MORE: &str = "query($o:String!,$r:String!,$n:Int!){repository(owner:$o,name:$r){issue(number:$n){viewerSubscription issueType{name} parent{number title state stateReason repository{nameWithOwner}} participants(first:27){totalCount nodes{login avatarUrl}} closedByPullRequestsReferences(first:5,includeClosedPrs:true){nodes{number title state isDraft repository{nameWithOwner}}}}}}";

pub fn issue(a: &Ask, full: &str, n: &str) -> Res<Doc> {
    let first = a.next.is_none();
    let api = format!("repos/{full}/issues/{n}");
    together!(
        r = info(a, full),
        v = a.c.list_as(&api, FULL),
        line = a.c.soon(a.c.list_as(a.next.unwrap_or(&format!("{api}/timeline?per_page=100")), FULL)),
        subs = maybe(if first { a.c.get(&format!("{api}/sub_issues?per_page=100")) } else { Ok(Value::Null) }),
        more = if first {
            let mut vars = owner(full);
            vars["n"] = json!(n.parse::<i64>().unwrap_or(0));
            a.c.soft_graphql(ISSUE_MORE, vars)
        } else {
            Ok(Value::Null)
        },
    );
    let (r, (v, _)) = (r?, v?);
    if !v.at("pull_request").is_null() {
        return pull(a, full, n, "");
    }
    let (line, next) = line?;
    let mut d = Doc::new("");
    frame(&mut d, &r, "Issues");
    d.title = format!("{full}#{n}");
    let write = r.b("permissions.triage") || r.b("permissions.push");
    let open = v.s("state") == "open";
    if first {
        let state = match (open, v.s("state_reason")) {
            (true, _) => badge(icon::ISSUE, "Open", SOLID[0]),
            (_, "not_planned") => badge(icon::SKIP, "Closed as not planned", SOLID[3]),
            (_, "duplicate") => badge(icon::SKIP, "Closed as duplicate", SOLID[3]),
            _ => badge(icon::CLOSED, "Closed", SOLID[1]),
        };
        let mut words = who(v.at("user"));
        words.push(grey(format!(" opened this issue {} • {}", ago(v.s("created_at")), plural(v.n("comments"), "comment"))));
        let mut buttons = Vec::new();
        if write || v.s("user.login") == &*a.c.me {
            buttons.extend([button("Edit", "act:E"), t(" ")]);
        }
        buttons.push(green("New issue", format!("/{full}/issues/new")));
        top(&mut d, &v, state, words, ("Issues", format!("/{full}/issues")), buttons);
        comment(&mut d, &v, full, &api, a, false);
        aside(&mut d, &v, more.unwrap_or_default().at("repository.issue"), full, write);
        let subs = subs.unwrap_or_default();
        if subs.as_array().is_some_and(|s| !s.is_empty()) {
            let all = subs.as_array().map_or(0, Vec::len) as i64;
            let done = subs.as_array().into_iter().flatten().filter(|s| s.s("state") == "closed").count() as i64;
            d.gap();
            d.open(vec![b("Sub-issues"), t("  "), count(&format!("{done} of {all}"))], progress(done, all, 10));
            for s in subs.as_array().into_iter().flatten() {
                d.row(route_of(s.s("html_url")).unwrap_or_default(), vec![mark(s), t(s.s("title"))], vec![grey(format!("#{}", s.n("number")))]);
            }
            d.close();
        }
    }
    common_acts(&mut d, &v, full, &r, &a.c.me);
    if write || v.s("user.login") == &*a.c.me {
        if open {
            d.act(
                'x',
                "Close issue",
                Do::Menu(vec![
                    act('c', "Close as completed", Do::Call(call("PATCH", api.clone(), json!({ "state": "closed", "state_reason": "completed" }), "closed"))),
                    act(
                        'n',
                        "Close as not planned",
                        Do::Call(call("PATCH", api.clone(), json!({ "state": "closed", "state_reason": "not_planned" }), "closed")),
                    ),
                    act(
                        'w',
                        "Close with comment",
                        form(
                            "Close with comment",
                            vec![field("/body", "Text", Kind::Long).must()],
                            call("POST", format!("{api}/comments"), json!({}), "closed").also(call("PATCH", api.clone(), json!({ "state": "closed" }), "")),
                        ),
                    ),
                ]),
            );
        } else {
            d.act('x', "Reopen issue", Do::Call(call("PATCH", api.clone(), json!({ "state": "open" }), "reopened")));
        }
    }
    let id = v.s("node_id");
    if write {
        d.act(
            'P',
            "Pin issue",
            Do::Menu(vec![
                act('p', "Pin issue", Do::Call(mutate("pinIssue", "PinIssueInput", json!({ "issueId": id }), "pinned"))),
                act('u', "Unpin issue", Do::Call(mutate("unpinIssue", "UnpinIssueInput", json!({ "issueId": id }), "unpinned"))),
            ]),
        );
        d.act(
            'T',
            "Transfer issue",
            form(
                "Transfer issue",
                vec![field("{repo}", "To (owner/name)", Kind::Line).must()],
                call("TRANSFER", id, json!({}), "moved").then(Then::Go(format!("/{full}/issues"))),
            ),
        );
        d.act('b', "Create a branch", repo::new_branch(full, r.s("default_branch")));
        d.act(
            'p',
            "Add sub-issue",
            form(
                "Add sub-issue",
                vec![field("{number}", "Issue number in this repository", Kind::Num).must()],
                call("SUBISSUE", api.clone(), json!({}), "added"),
            ),
        );
    }
    if r.b("permissions.admin") {
        d.act(
            'X',
            "Delete issue",
            Do::Call(
                mutate("deleteIssue", "DeleteIssueInput", json!({ "issueId": id }), "deleted")
                    .ask("Delete this issue for good?")
                    .type_in(n)
                    .then(Then::Go(format!("/{full}/issues"))),
            ),
        );
    }
    timeline(&mut d, &line, full, a, &r, &HashMap::new());
    if a.c.half && line.is_null() {
        d.line(vec![grey("Loading the comments…")], vec![]);
    }
    if next.is_none() {
        let may = write || v.s("user.login") == &*a.c.me;
        write_box(
            &mut d,
            if !may {
                ""
            } else if open {
                "Close issue"
            } else {
                "Reopen issue"
            },
        );
    }
    d.next = next;
    Ok(d)
}

/// The rarer things that happen, in the web's words.
fn happened(e: &str) -> String {
    match e {
        "locked" => "locked and limited conversation to collaborators",
        "unlocked" => "unlocked this conversation",
        "pinned" => "pinned this issue",
        "unpinned" => "unpinned this issue",
        "transferred" => "transferred this issue",
        "marked_as_duplicate" => "marked this as a duplicate",
        "unmarked_as_duplicate" => "marked this as not a duplicate",
        "ready_for_review" => "marked this pull request as ready for review",
        "convert_to_draft" => "marked this pull request as draft",
        "head_ref_deleted" => "deleted the branch",
        "head_ref_restored" => "restored the branch",
        "base_ref_changed" => "changed the base branch",
        "base_ref_force_pushed" => "force-pushed the base branch",
        "auto_merge_enabled" => "enabled auto-merge",
        "auto_merge_disabled" => "disabled auto-merge",
        "auto_squash_enabled" => "enabled auto-merge (squash)",
        "auto_rebase_enabled" => "enabled auto-merge (rebase)",
        "added_to_merge_queue" => "added this pull request to the merge queue",
        "removed_from_merge_queue" => "removed this pull request from the merge queue",
        "review_dismissed" => "dismissed a review",
        "added_to_project_v2" => "added this to a project",
        "removed_from_project_v2" => "removed this from a project",
        "project_v2_item_status_changed" => "moved this in a project",
        "issue_type_added" => "added an issue type",
        "issue_type_changed" => "changed the issue type",
        "issue_type_removed" => "removed the issue type",
        "sub_issue_added" => "added a sub-issue",
        "sub_issue_removed" => "removed a sub-issue",
        "parent_issue_added" => "added a parent issue",
        "parent_issue_removed" => "removed a parent issue",
        "comment_deleted" => "deleted a comment",
        "connected" => "linked a pull request that will close this issue",
        "disconnected" => "removed a link to a pull request",
        "deployed" => "deployed this",
        other => return other.replace(['_', '-'], " "),
    }
    .into()
}

/// Comments and what happened between them.
fn timeline(d: &mut Doc, line: &Value, full: &str, a: &Ask, r: &Value, threads: &HashMap<i64, Vec<&Value>>) {
    let push = r.b("permissions.push");
    let mut near = false; // the last line was an event: no gap between two
    for e in line.as_array().into_iter().flatten() {
        let kind = e.s("event");
        let who = if e.s("actor.login").is_empty() { e.s("user.login") } else { e.s("actor.login") };
        let mut event = |d: &mut Doc, m: Span, words: Vec<Span>, go: String, at: &str| {
            if !near {
                d.gap();
            }
            near = true;
            let user = if e.at("actor").is_null() { e.at("user") } else { e.at("actor") };
            let mut left = vec![t("  "), m, mug(&face(user), format!("/{who}")), t(" "), b(who), t(" ")];
            left.extend(words);
            if go.is_empty() { d.free(Block::Row { left, right: vec![grey(ago(at))], indent: 0 }) } else { d.row(go, left, vec![grey(ago(at))]) }
        };
        let at = e.s("created_at");
        match kind {
            "commented" => {
                let i = comment(d, e, full, &format!("repos/{full}/issues/comments/{}", e.n("id")), a, push);
                let body = quote(e.s("body"));
                d.items[i].acts.insert(
                    0,
                    act(
                        'r',
                        "Quote reply",
                        form(
                            "Comment",
                            vec![field("/body", "Text", Kind::Long).is(body).must()],
                            call("POST", e.s("issue_url").trim_start_matches("https://api.github.com/").to_string() + "/comments", json!({}), "sent"),
                        ),
                    ),
                );
                near = false;
            }
            "reviewed" => {
                let (m, w) = match e.s("state") {
                    "approved" => (ic(icon::CHECK, GREEN), "approved these changes"),
                    "changes_requested" => (ic(icon::DIFF, RED), "requested changes"),
                    "dismissed" => (ic(icon::X, GREY), "had a review dismissed"),
                    _ => (ic(icon::EYE, GREY), "reviewed"),
                };
                let id = e.n("id");
                event(d, m, vec![t(w)], String::new(), e.s("submitted_at"));
                if !e.s("body").trim().is_empty() {
                    comment(d, e, full, &format!("repos/{full}/pulls/{}/reviews/{id}", e.s("pull_request_url").rsplit('/').next().unwrap_or("")), a, false);
                }
                for th in threads.get(&id).into_iter().flatten() {
                    thread(d, th, full, a, push, true);
                }
                near = threads.get(&id).is_none() && e.s("body").trim().is_empty();
            }
            "committed" => {
                let sha = e.s("sha");
                if !near {
                    d.gap();
                }
                near = true;
                d.row(
                    format!("/{full}/commit/{sha}"),
                    vec![t("  "), ic(icon::COMMIT, GREY), grey(first_line(e.s("message")))],
                    vec![grey(sha.get(..7).unwrap_or(""))],
                );
            }
            "closed" => {
                let sha = e.s("commit_id");
                let words = match e.s("state_reason") {
                    "not_planned" => "closed this as not planned",
                    "duplicate" => "closed this as a duplicate",
                    "completed" => "closed this as completed",
                    _ => "closed this",
                };
                event(
                    d,
                    ic(icon::CLOSED, PURPLE),
                    vec![grey(words), b(if sha.is_empty() { String::new() } else { format!(" in {}", &sha[..7.min(sha.len())]) })],
                    if sha.is_empty() { String::new() } else { format!("/{full}/commit/{sha}") },
                    at,
                );
            }
            "reopened" => event(d, ic(icon::ISSUE, GREEN), vec![grey("reopened this")], String::new(), at),
            "merged" => event(
                d,
                ic(icon::MERGE, PURPLE),
                vec![grey("merged commit "), b(e.s("commit_id").get(..7).unwrap_or(""))],
                format!("/{full}/commit/{}", e.s("commit_id")),
                at,
            ),
            "labeled" | "unlabeled" => event(
                d,
                ic(icon::TAG, GREY),
                vec![grey(if kind == "labeled" { "added " } else { "removed " }), label(e.s("label.name"), e.s("label.color"))],
                String::new(),
                at,
            ),
            "assigned" | "unassigned" => event(
                d,
                ic(icon::PERSON, GREY),
                if e.s("assignee.login") == who {
                    vec![grey(if kind == "assigned" { "self-assigned this" } else { "removed their assignment" })]
                } else {
                    vec![grey(if kind == "assigned" { "assigned " } else { "unassigned " }), b(e.s("assignee.login"))]
                },
                String::new(),
                at,
            ),
            "milestoned" | "demilestoned" => event(
                d,
                ic(icon::STONE, GREY),
                vec![grey(if kind == "milestoned" { "added this to the " } else { "removed this from the " }), b(e.s("milestone.title")), grey(" milestone")],
                String::new(),
                at,
            ),
            "renamed" => event(
                d,
                ic(icon::PENCIL, GREY),
                vec![grey(format!("changed the title from {} to ", e.s("rename.from"))), b(e.s("rename.to"))],
                String::new(),
                at,
            ),
            "cross-referenced" => {
                let s = e.at("source.issue");
                event(
                    d,
                    ic(icon::LINK, GREY),
                    vec![grey("mentioned this in "), mark(s), b(s.s("title")), grey(format!("  {}#{}", s.s("repository.full_name"), s.n("number")))],
                    route_of(s.s("html_url")).unwrap_or_default(),
                    at,
                );
            }
            "referenced" => {
                let sha = e.s("commit_id");
                if !sha.is_empty() {
                    let repo = e.s("commit_url").split("/repos/").nth(1).and_then(|x| x.split("/commits").next()).unwrap_or(full);
                    event(
                        d,
                        ic(icon::COMMIT, GREY),
                        vec![grey("added a commit that references this issue "), b(&sha[..7.min(sha.len())])],
                        format!("/{repo}/commit/{sha}"),
                        at,
                    );
                }
            }
            "review_requested" | "review_request_removed" => {
                let of = format!("{}{}", e.s("requested_reviewer.login"), e.s("requested_team.name"));
                event(
                    d,
                    ic(icon::EYE, GREY),
                    vec![grey(if kind == "review_requested" { "requested a review from " } else { "removed the request for review from " }), b(of)],
                    String::new(),
                    at,
                );
            }
            "head_ref_force_pushed" => event(
                d,
                ic(icon::PUSH, GREY),
                vec![grey("force-pushed the branch to "), b(e.s("commit_id").get(..7).unwrap_or(""))],
                format!("/{full}/commit/{}", e.s("commit_id")),
                at,
            ),
            "subscribed" | "unsubscribed" | "mentioned" => {}
            "commit-commented" | "line-commented" => {}
            other => event(d, ic(icon::DOT, GREY), vec![grey(happened(other))], String::new(), at),
        }
    }
}

// ---------------------------------------------------------------- pull requests

const THREADS: &str = "query($o:String!,$r:String!,$n:Int!){repository(owner:$o,name:$r){pullRequest(number:$n){id viewerCanEnableAutoMerge autoMergeRequest{mergeMethod} mergeStateStatus isDraft reviewDecision reviews(states:PENDING,first:1){nodes{id comments{totalCount}}} viewerSubscription participants(first:27){totalCount nodes{login avatarUrl}} latestReviews(first:20){nodes{state author{login avatarUrl}}} closingIssuesReferences(first:5){nodes{number title state stateReason repository{nameWithOwner}}} files(first:100){nodes{path viewerViewedState}} reviewThreads(first:100){nodes{id isResolved isOutdated path line originalLine diffSide comments(first:50){nodes{id databaseId body bodyHTML createdAt url authorAssociation isMinimized minimizedReason author{login avatarUrl __typename} diffHunk pullRequestReview{databaseId} reactionGroups{content viewerHasReacted reactors{totalCount}}}}}}}}}";

/// A conversation about a line.
fn thread(d: &mut Doc, th: &Value, full: &str, a: &Ask, push: bool, hunk: bool) {
    let all = th.a("comments.nodes");
    let Some(first) = all.first() else { return };
    let n = first.s("url").split("/pull/").nth(1).and_then(|x| x.split(['#', '/']).next()).unwrap_or("").to_string();
    let line = if th.n("line") > 0 { th.n("line") } else { th.n("originalLine") };
    let done = th.b("isResolved");
    d.gap();
    d.item(Item { go: Some(format!("/{full}/pull/{n}/files#{}:{line}", th.s("path"))), mark: true, ..Item::default() });
    let state = if done {
        pill("Resolved", GREEN)
    } else if th.b("isOutdated") {
        pill("Outdated", YELLOW)
    } else {
        t("")
    };
    d.put(Block::Open { head: true, color: FAINT });
    d.put(Block::Row { left: vec![b(th.s("path")), grey(format!(" line {line}"))], right: vec![state], indent: 0 });
    d.free(Block::Split);
    let (name, kind, w) = if done {
        ("unresolveReviewThread", "UnresolveReviewThreadInput", "Unresolve conversation")
    } else {
        ("resolveReviewThread", "ResolveReviewThreadInput", "Resolve conversation")
    };
    let turn = act('v', w, Do::Call(mutate(name, kind, json!({ "threadId": th.s("id") }), if done { "unresolved" } else { "resolved" })));
    let answer = act(
        'r',
        "Reply",
        form(
            "Answer",
            vec![field("/body", "Text", Kind::Long).must()],
            call("POST", format!("repos/{full}/pulls/{n}/comments/{}/replies", first.n("databaseId")), json!({}), "sent"),
        ),
    );
    d.act_here('r', "Reply", answer.what.clone());
    d.act_here('v', w, turn.what.clone());
    if hunk {
        let lines = code::patch(first.s("diffHunk"));
        let lang = code::of_file(th.s("path"));
        for l in lines.iter().skip(lines.len().saturating_sub(4)) {
            d.put(code::diff_block(l, &lang));
        }
    }
    if done && hunk {
        d.put(Block::Row { left: vec![grey(format!("{} comments, resolved: Enter shows them", all.len()))], right: vec![], indent: 0 });
        d.free(Block::Close);
        return;
    }
    for x in all {
        let i = comment(d, x, full, &format!("repos/{full}/pulls/comments/{}", x.n("databaseId")), a, push);
        d.items[i].acts.insert(0, turn.clone());
        d.items[i].acts.insert(0, answer.clone());
    }
    d.with(vec![answer.clone()], vec![button("Reply…", "")], vec![]);
    d.items.last_mut().expect("just added").acts[0].key = '\n';
    d.with(vec![turn.clone()], vec![button(if done { "Unresolve conversation" } else { "Resolve conversation" }, "")], vec![]);
    d.items.last_mut().expect("just added").acts[0].key = '\n';
    d.free(Block::Close);
}

pub fn pull(a: &Ask, full: &str, n: &str, tab: &str) -> Res<Doc> {
    let num: i64 = n.parse().unwrap_or(0);
    let api = format!("repos/{full}/pulls/{n}");
    let first = a.next.is_none();
    let mut vars = owner(full);
    vars["n"] = json!(num);
    let list = match tab {
        "commits" => format!("{api}/commits?per_page=100"),
        "files" | "changes" => format!("{api}/files?per_page=100"),
        "checks" => format!("{api}?"),
        _ => format!("repos/{full}/issues/{n}/timeline?per_page=100"),
    };
    together!(
        r = info(a, full),
        v = a.c.list_as(&api, FULL),
        line = {
            let l = a.c.list_as(a.next.unwrap_or(&list), FULL);
            if tab.is_empty() { a.c.soon(l) } else { l }
        },
        th = a.c.soon(a.c.graphql(THREADS, vars)),
        ck = maybe(if first {
            a.c.get(&format!("repos/{full}/commits/{}/check-runs?per_page=100", enc(&format!("refs/pull/{n}/head"))))
        } else {
            Ok(Value::Null)
        }),
    );
    let (r, (v, _), (line, next), th) = (r?, v?, line?, th?);
    let ck = ck.unwrap_or_default();
    let q = th.at("repository.pullRequest");
    let id = q.s("id").to_string();
    let write = r.b("permissions.push");
    let (open, merged, draft) = (v.s("state") == "open", v.b("merged"), v.b("draft"));
    let head = v.s("head.sha").to_string();
    let base = v.s("base.ref");
    let own = v.s("user.login") == &*a.c.me;
    let pending = q.at("reviews.nodes.0");

    let mut d = Doc::new("");
    frame(&mut d, &r, "Pull requests");
    d.title = format!("{full}#{n}");
    let web_url = format!("/{full}/pull/{n}");
    if first {
        let state = if merged {
            badge(icon::MERGE, "Merged", SOLID[1])
        } else if !open {
            badge(icon::PULL_CLOSED, "Closed", SOLID[2])
        } else if draft {
            badge(icon::DRAFT, "Draft", SOLID[3])
        } else {
            badge(icon::PULL, "Open", SOLID[0])
        };
        let branch = |s: &str| c(format!(" {s} "), BLUE).on(dim(BLUE));
        let by = if merged && !v.at("merged_by").is_null() { v.at("merged_by") } else { v.at("user") };
        let mut words = who(by);
        words.push(grey(format!(" {} {} into ", if merged { "merged" } else { "wants to merge" }, plural(v.n("commits"), "commit"))));
        words.extend([branch(base).to(format!("/{full}/tree/{}", crate::gh::enc_path(base))), grey(" from ")]);
        words.push(branch(if v.s("head.repo.full_name") == full { v.s("head.ref") } else { v.s("head.label") }));
        words.extend([c(format!("  +{} ", many(v.n("additions"))), GREEN), c(format!("−{}", many(v.n("deletions"))), RED)]);
        words.push(grey(format!("  {}", ago(if merged { v.s("merged_at") } else { v.s("created_at") }))));
        let mut buttons = Vec::new();
        if write || own {
            buttons.extend([button("Edit", "act:E"), t(" ")]);
        }
        buttons.push(green(format!("{} Code {}", icon::CODE, icon::DOWN), "act:L"));
        top(&mut d, &v, state, words, ("Pull requests", format!("/{full}/pulls")), buttons);
        d.blocks.pop(); // (the tabs have a line of their own)
        d.gap();
        let end = match ck.a("check_runs") {
            [] => "",
            x if x.iter().any(|r| r.s("conclusion") == "failure") => "FAILURE",
            x if x.iter().any(|r| r.s("status") != "completed") => "PENDING",
            _ => "SUCCESS",
        };
        let tabs: Vec<_> = [
            ("", "Conversation", v.n("comments") + v.n("review_comments")),
            ("commits", "Commits", v.n("commits")),
            ("checks", "Checks", ck.n("total_count")),
            ("files", "Files changed", v.n("changed_files")),
        ]
        .into_iter()
        .map(|(k, name, n)| {
            let to = if k.is_empty() { web_url.clone() } else { format!("{web_url}/{k}") };
            (name.to_string(), if n > 0 { many(n) } else { String::new() }, to, k == tab || k == "files" && tab == "changes")
        })
        .collect();
        d.under(&tabs, vec![rollup(end), t(" ")]);
        if tab.is_empty() {
            aside(&mut d, &v, q, full, write);
        }
    }

    // everything that can be done with it
    let mut whole = v.clone();
    whole["number"] = json!(num);
    d.act('C', "Commits", Do::Go(format!("{web_url}/commits")));
    d.act('f', "Files changed", Do::Go(format!("{web_url}/files")));
    d.act('h', "Checks", Do::Go(format!("{web_url}/checks")));
    let words = || field("/variables/i/body", "Text", Kind::Long);
    let review = |ev: &str, done: &str| {
        let (name, kind) =
            if pending.is_null() { ("addPullRequestReview", "AddPullRequestReviewInput") } else { ("submitPullRequestReview", "SubmitPullRequestReviewInput") };
        mutate(name, kind, json!({ "pullRequestId": id, "event": ev }), done)
    };
    if open || !pending.is_null() {
        let mut m = Vec::new();
        if !own {
            m.push(act('a', "Approve", form("Approve", vec![words()], review("APPROVE", "approved"))));
            m.push(act('x', "Request changes", form("Request changes", vec![words().must()], review("REQUEST_CHANGES", "sent"))));
        }
        m.push(act('c', "Comment", form("Finish your review", vec![if pending.is_null() { words().must() } else { words() }], review("COMMENT", "sent"))));
        if !pending.is_null() {
            m.push(act(
                'd',
                "Discard my pending review",
                Do::Call(
                    mutate("deletePullRequestReview", "DeletePullRequestReviewInput", json!({ "pullRequestReviewId": pending.s("id") }), "discarded")
                        .ask("Discard your pending review?"),
                ),
            ));
        }
        let notes = pending.n("comments.totalCount");
        d.act('v', if notes > 0 { format!("Finish your review ({notes})") } else { "Review changes".into() }, Do::Menu(m));
    }
    if open && write {
        let state = v.s("mergeable_state");
        let title = format!("{} (#{n})", v.s("title"));
        let how = |m: &str, label: &str| {
            let mut f = Vec::new();
            if m != "rebase" {
                f.push(field("/commit_title", "Commit title", Kind::Line).is(if m == "merge" {
                    format!("Merge pull request #{n} from {}", v.s("head.label").replace(':', "/"))
                } else {
                    title.clone()
                }));
                f.push(field("/commit_message", "Commit text", Kind::Long).is(if m == "merge" { v.s("title") } else { "" }));
            }
            let warn = match state {
                "blocked" => " The rules of the branch do not allow it yet.",
                "dirty" => " It has conflicts.",
                "unstable" => " Not all checks passed.",
                "behind" => " The branch is behind.",
                _ => "",
            };
            form(
                label.to_string(),
                f,
                call("PUT", format!("{api}/merge"), json!({ "merge_method": m, "sha": head }), "merged").ask(format!("Merge #{n} into {base}?{warn}")),
            )
        };
        let mut m = Vec::new();
        for (on, k, key, w) in [
            ("allow_merge_commit", "merge", 'm', "Create a merge commit"),
            ("allow_squash_merge", "squash", 's', "Squash and merge"),
            ("allow_rebase_merge", "rebase", 'r', "Rebase and merge"),
        ] {
            if r.at(on).as_bool().unwrap_or(true) {
                m.push(act(key, w, how(k, w)));
            }
        }
        if q.at("autoMergeRequest").is_null() {
            for (k, key, w) in [("SQUASH", 'S', "Enable auto-merge (squash)"), ("MERGE", 'A', "Enable auto-merge (merge commit)")] {
                m.push(act(
                    key,
                    w,
                    Do::Call(mutate(
                        "enablePullRequestAutoMerge",
                        "EnablePullRequestAutoMergeInput",
                        json!({ "pullRequestId": id, "mergeMethod": k }),
                        "auto-merge is on",
                    )),
                ));
            }
        } else {
            m.push(act(
                'A',
                "Disable auto-merge",
                Do::Call(mutate("disablePullRequestAutoMerge", "DisablePullRequestAutoMergeInput", json!({ "pullRequestId": id }), "auto-merge is off")),
            ));
        }
        d.act('m', "Merge pull request", Do::Menu(m));
        d.act('U', "Update branch", Do::Call(call("PUT", format!("{api}/update-branch"), json!({ "expected_head_sha": head }), "updating")));
        d.act(
            'R',
            "Reviewers",
            form(
                "Request a review",
                vec![
                    field(
                        "/reviewers",
                        "From (space picks)",
                        Kind::From { path: format!("repos/{full}/collaborators?per_page=100"), value: "login", words: "login", many: true },
                    )
                    .is(v.a("requested_reviewers").iter().map(|u| u.s("login")).collect::<Vec<_>>().join("\n")),
                ],
                call("POST", format!("{api}/requested_reviewers"), json!({}), "requested"),
            ),
        );
    }
    d.act('L', "Check out in a clone", Do::Checkout { repo: full.into(), number: num });
    common_acts(&mut d, &whole, full, &r, &a.c.me);
    if open && (write || own) {
        if draft {
            d.act(
                'D',
                "Ready for review",
                Do::Call(mutate("markPullRequestReadyForReview", "MarkPullRequestReadyForReviewInput", json!({ "pullRequestId": id }), "ready")),
            );
        } else {
            d.act(
                'D',
                "Convert to draft",
                Do::Call(mutate("convertPullRequestToDraft", "ConvertPullRequestToDraftInput", json!({ "pullRequestId": id }), "a draft")),
            );
        }
        d.act(
            'B',
            "Change base branch",
            form(
                "Change base branch",
                vec![
                    field("/base", "Branch", Kind::From { path: format!("repos/{full}/branches?per_page=100"), value: "name", words: "name", many: false })
                        .is(base)
                        .must(),
                ],
                call("PATCH", api.clone(), json!({}), "changed"),
            ),
        );
        d.act(
            'x',
            "Close pull request",
            Do::Call(call("PATCH", api.clone(), json!({ "state": "closed" }), "closed").ask(format!("Close #{n} without merging?"))),
        );
    } else if !merged && (write || own) {
        d.act('x', "Reopen pull request", Do::Call(call("PATCH", api.clone(), json!({ "state": "open" }), "reopened")));
    }
    if merged && write {
        d.act(
            'V',
            "Revert",
            Do::Call(
                mutate("revertPullRequest", "RevertPullRequestInput", json!({ "pullRequestId": id }), "a pull request that reverts it is open")
                    .then(Then::Go(format!("/{full}/pulls"))),
            ),
        );
    }
    if !open && !v.at("head.repo").is_null() && v.s("head.repo.full_name") == full && write {
        d.act(
            'X',
            "Delete branch",
            Do::Call(
                call("DELETE", format!("repos/{full}/git/refs/heads/{}", crate::gh::enc_path(v.s("head.ref"))), Value::Null, "the branch is deleted")
                    .ask(format!("Delete the branch {}?", v.s("head.ref"))),
            ),
        );
    }

    let threads = q.a("reviewThreads.nodes");
    match tab {
        "commits" => {
            d.plain_box();
            line.as_array().into_iter().flatten().for_each(|x| commit_row(&mut d, x, full));
            d.close();
        }
        "checks" => {
            checks(&mut d, &ck, full, false);
            if ck.a("check_runs").is_empty() {
                d.gap();
                d.say(vec![grey("There are no checks for this pull request.")]);
            } else if ck.a("check_runs").iter().any(|r| r.s("status") != "completed") {
                d.again = Some(15);
            }
            return Ok(d);
        }
        "files" | "changes" => {
            let viewed: HashMap<&str, bool> = q.a("files.nodes").iter().map(|f| (f.s("path"), f.s("viewerViewedState") == "VIEWED")).collect();
            let files = line.as_array().cloned().unwrap_or_default();
            let start = d.items.len();
            if first && d.acts.iter().any(|a| a.key == 'v') {
                d.line(vec![], vec![green(format!("Review changes {}", icon::DOWN), "act:v")]);
            }
            d.nav_quiet = true;
            d.nav_head("Files");
            files.iter().for_each(|f| repo::file_entry(&mut d, f));
            diff(&mut d, &files, full, &head, |d, path, l, acts, under| {
                if l.side == code::Side::Hunk {
                    return;
                }
                let (side, n) = if l.side == code::Side::Old { ("LEFT", l.old) } else { ("RIGHT", l.new) };
                if under {
                    for th in threads.iter().filter(|x| x.s("path") == path && x.n("line") == i64::from(n) && x.s("diffSide") == side) {
                        thread(d, th, full, a, write, false);
                        d.gap();
                    }
                    return;
                }
                let one = |label: &str, text: String| {
                    form(
                        format!("{label}: {path}:{n}"),
                        vec![field("/body", "Text", Kind::Long).is(text).must()],
                        call("POST", format!("{api}/comments"), json!({ "commit_id": head, "path": path, "line": n, "side": side }), "sent"),
                    )
                };
                acts.push(act('c', "Comment on this line", one("Comment", String::new())));
                acts.push(act(
                    'r',
                    "Add to my review (v sends it)",
                    form(
                        format!("Add to my review: {path}:{n}"),
                        vec![field("/variables/i/body", "Text", Kind::Long).must()],
                        mutate(
                            "addPullRequestReviewThread",
                            "AddPullRequestReviewThreadInput",
                            json!({ "pullRequestId": id, "path": path, "line": n, "side": side }),
                            "kept for your review",
                        ),
                    ),
                ));
                if side == "RIGHT" {
                    acts.push(act('s', "Suggest a change", one("Suggest", format!("```suggestion\n{}\n```\n", l.text))));
                }
            });
            for i in d.items[start..].iter_mut().filter(|i| i.mark && viewed.contains_key(i.anchor.as_str())) {
                let seen = viewed[i.anchor.as_str()];
                let (name, kind, w) = if seen {
                    ("unmarkFileAsViewed", "UnmarkFileAsViewedInput", "not viewed")
                } else {
                    ("markFileAsViewed", "MarkFileAsViewedInput", "viewed")
                };
                i.acts.push(act(' ', format!("mark as {w}"), Do::Call(mutate(name, kind, json!({ "pullRequestId": id, "path": i.anchor }), w))));
            }
            for (b_, i) in &mut d.blocks {
                let seen = i.and_then(|i| d.items.get(i)).is_some_and(|i| i.mark && viewed.get(i.anchor.as_str()) == Some(&true));
                if let (true, Block::Row { right, .. }) = (seen, b_) {
                    right.insert(0, c(format!("{} Viewed  ", icon::CHECK), GREEN));
                }
            }
            let old: Vec<&Value> = threads.iter().filter(|x| x.b("isOutdated") || x.n("line") == 0).collect();
            if !old.is_empty() {
                d.gap();
                d.line(vec![b("Outdated comments")], vec![]);
                old.into_iter().for_each(|x| thread(&mut d, x, full, a, write, true));
            }
        }
        _ => {
            if first {
                comment(&mut d, &whole, full, &api, a, false);
            }
            let mut by: HashMap<i64, Vec<&Value>> = HashMap::new();
            for x in threads {
                by.entry(x.n("comments.nodes.0.pullRequestReview.databaseId")).or_default().push(x);
            }
            timeline(&mut d, &line, full, a, &r, &by);
            if a.c.half && line.is_null() {
                d.line(vec![grey("Loading the comments…")], vec![]);
            }
            if next.is_none() {
                checks(&mut d, &ck, full, true);
                if open {
                    let (w, more, color) = match v.s("mergeable_state") {
                        "clean" | "has_hooks" => ("No conflicts with base branch", "Merging can be performed automatically.", GREEN),
                        "dirty" => ("This branch has conflicts that must be resolved", "Resolve them in a clone (L checks it out).", GREY),
                        "blocked" => ("Merging is blocked", "The rules of the base branch are not met yet: reviews or checks are missing.", RED),
                        "behind" => ("This branch is out-of-date with the base branch", "Merge the latest changes from it into this branch.", YELLOW),
                        "unstable" => ("Some checks were not successful", "Merging can still be performed.", YELLOW),
                        "draft" => ("This pull request is still a work in progress", "Draft pull requests cannot be merged.", GREY),
                        _ => ("Checking for the ability to merge automatically…", "Hang in there while GitHub checks the branch.", GREY),
                    };
                    d.gap();
                    d.free(Block::Open { head: false, color });
                    let up = if write && v.s("mergeable_state") == "behind" { vec![button("Update branch", "act:U")] } else { vec![] };
                    d.line(vec![ic(if color == GREEN { icon::CHECK } else { icon::ALERT }, color), b(w)], up);
                    d.line(vec![t("  "), grey(more)], vec![]);
                    if !q.at("autoMergeRequest").is_null() {
                        d.line(vec![t("  "), grey("Auto-merge is on: it merges once all requirements are met.")], vec![]);
                    }
                    if write || own && draft {
                        d.free(Block::Split);
                        let go = if draft { button("Ready for review", "act:D") } else { green(format!("Merge pull request {}", icon::DOWN), "act:m") };
                        d.line(vec![go], vec![]);
                    }
                    d.free(Block::Close);
                } else if merged {
                    d.gap();
                    d.free(Block::Open { head: false, color: PURPLE });
                    let gone = if write && !v.at("head.repo").is_null() && v.s("head.repo.full_name") == full {
                        vec![button("Delete branch", "act:X")]
                    } else {
                        vec![]
                    };
                    d.line(vec![ic(icon::MERGE, PURPLE), b("Pull request successfully merged and closed")], gone);
                    d.free(Block::Close);
                }
                let may = !merged && (write || own);
                write_box(
                    &mut d,
                    if !may {
                        ""
                    } else if open {
                        "Close pull request"
                    } else {
                        "Reopen pull request"
                    },
                );
            }
            if ck.a("check_runs").iter().any(|r| r.s("status") != "completed") {
                d.again = Some(30);
            }
        }
    }
    d.next = next;
    Ok(d)
}

// ---------------------------------------------------------------- labels, milestones

fn label_form(title: &str, v: &Value, x: Call) -> Do {
    form(
        title,
        vec![
            field(if v.is_null() { "/name" } else { "/new_name" }, "Name", Kind::Line).is(v.s("name")).must(),
            field("/color", "Colour (6 hex digits)", Kind::Line).is(if v.is_null() { "0e8a16" } else { v.s("color") }).must(),
            field("/description", "Description", Kind::Line).is(v.s("description")),
        ],
        x,
    )
}

pub fn labels(a: &Ask, full: &str) -> Res<Doc> {
    together!(r = info(a, full), v = a.c.list(a.next.unwrap_or(&format!("repos/{full}/labels?per_page=100"))));
    let (r, (v, next)) = (r?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Issues");
    d.title = format!("{full} · labels");
    let write = r.b("permissions.triage") || r.b("permissions.push");
    if write {
        d.act('n', "New label", label_form("New label", &Value::Null, call("POST", format!("repos/{full}/labels"), json!({}), "made")));
    }
    if a.next.is_none() {
        d.name("Labels", if write { vec![green("New label", "act:n")] } else { vec![] });
    }
    let n = v.as_array().map_or(0, Vec::len);
    d.list(a.next.is_none(), vec![b(format!("{n}{} labels", if next.is_some() { "+" } else { "" }))], vec![]);
    for l in v.as_array().into_iter().flatten() {
        d.between();
        d.item(Item { go: Some(format!("/{full}/labels/{}", enc(l.s("name")))), ..Item::default() });
        d.put(Block::Cells { a: vec![label(l.s("name"), l.s("color"))], b: vec![grey(l.s("description"))], right: vec![], share: 30 });
        if write {
            let api = format!("repos/{full}/labels/{}", enc(l.s("name")));
            d.act_here('E', "Edit", label_form("Edit the label", l, call("PATCH", api.clone(), json!({}), "changed")));
            d.act_here('X', "Delete", Do::Call(call("DELETE", api, Value::Null, "deleted").ask(format!("Delete the label {}?", l.s("name")))));
        }
    }
    none(&mut d, "No labels!");
    d.close();
    d.next = next;
    Ok(d)
}

pub fn labelled(a: &Ask, full: &str, name: &str) -> Res<Doc> {
    let route = format!("/{full}/issues?q={}", enc(&format!("is:open label:\"{name}\"")));
    let (path, query) = parts(&route);
    list(&Ask { c: a.c, path, query, next: a.next, route: &route }, full, "issue")
}

fn stone_form(title: &str, v: &Value, x: Call) -> Do {
    form(
        title,
        vec![
            field("/title", "Title", Kind::Line).is(v.s("title")).must(),
            field("/description", "Description", Kind::Long).is(v.s("description")),
            field("{due}", "Due (2026-01-31)", Kind::Line).is(v.s("due_on").get(..10).unwrap_or("")),
        ],
        x,
    )
}

pub fn milestones(a: &Ask, full: &str) -> Res<Doc> {
    let state = if a.q("state").is_empty() { "open" } else { a.q("state") };
    together!(r = info(a, full), v = a.c.list(a.next.unwrap_or(&format!("repos/{full}/milestones?per_page=100&state={state}"))));
    let (r, (v, next)) = (r?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Issues");
    d.title = format!("{full} · milestones");
    let write = r.b("permissions.triage") || r.b("permissions.push");
    let open = state == "open";
    d.act('x', if open { "Closed" } else { "Open" }, Do::Go(a.with("state", if open { "closed" } else { "" })));
    if write {
        d.act('n', "New milestone", stone_form("New milestone", &Value::Null, call("POST", format!("repos/{full}/milestones"), json!({}), "made")));
    }
    if a.next.is_none() {
        d.name("Milestones", if write { vec![green("New milestone", "act:n")] } else { vec![] });
    }
    let on = |w: &str, k: &str, on: bool| if on { b(w) } else { grey(w) }.to(a.with("state", k));
    d.list(a.next.is_none(), vec![ic(icon::STONE, GREY), on("Open", "", open), t("   "), on("Closed", "closed", !open)], vec![]);
    for m in v.as_array().into_iter().flatten() {
        let (o, cl) = (m.n("open_issues"), m.n("closed_issues"));
        d.between();
        d.row(format!("/{full}/milestone/{}", m.n("number")), vec![b(m.s("title"))], progress(cl, o + cl, 24));
        let due = if m.s("due_on").is_empty() { "No due date".into() } else { format!("Due by {}", date(m.s("due_on"))) };
        let part = if o + cl > 0 { cl * 100 / (o + cl) } else { 0 };
        d.put(Block::Row {
            left: vec![grey(format!("{due} • Last updated {}", ago(m.s("updated_at"))))],
            right: vec![b(format!("{part}%")), grey(" complete  "), b(o.to_string()), grey(" open  "), b(cl.to_string()), grey(" closed")],
            indent: 0,
        });
        if !m.s("description").is_empty() {
            d.put(Block::Row { left: vec![grey(first_line(m.s("description")))], right: vec![], indent: 0 });
        }
        if write {
            let api = format!("repos/{full}/milestones/{}", m.n("number"));
            d.act_here('E', "Edit", stone_form("Edit the milestone", m, call("PATCH", api.clone(), json!({}), "changed")));
            d.act_here(
                'c',
                if open { "Close" } else { "Reopen" },
                Do::Call(call("PATCH", api.clone(), json!({ "state": if state == "open" { "closed" } else { "open" } }), "changed")),
            );
            d.act_here('X', "Delete", Do::Call(call("DELETE", api, Value::Null, "deleted").ask(format!("Delete the milestone {}?", m.s("title")))));
        }
    }
    none(&mut d, "There aren't any milestones here.");
    d.close();
    d.next = next;
    Ok(d)
}

pub fn milestone(a: &Ask, full: &str, n: &str) -> Res<Doc> {
    let m = a.c.get(&format!("repos/{full}/milestones/{n}"))?;
    let route = format!("/{full}/issues?q={}", enc(&format!("milestone:\"{}\"", m.s("title"))));
    let (path, query) = parts(&route);
    let mut d = list(&Ask { c: a.c, path, query, next: a.next, route: &route }, full, "issue")?;
    d.title = format!("{full} · {}", m.s("title"));
    Ok(d)
}

// ---------------------------------------------------------------- discussions

const DISCUSSION: &str = "number title upvoteCount createdAt updatedAt isAnswered author{login} comments{totalCount} category{name} repository{nameWithOwner}";

pub fn my_discussions(a: &Ask) -> Res<Doc> {
    let me = &a.c.me;
    let mut d = Doc::new("Discussions");
    let v = a.c.graphql(
        &format!("query($q:String!,$a:String){{search(type:DISCUSSION,query:$q,first:50,after:$a){{pageInfo{{hasNextPage endCursor}} nodes{{...on Discussion{{{DISCUSSION}}}}}}}}}"),
        json!({ "q": format!("involves:{me} sort:updated-desc"), "a": a.next }),
    )?;
    if a.next.is_none() {
        d.name("Discussions", vec![]);
    }
    d.plain_box();
    v.a("search.nodes").iter().for_each(|x| discussion_row(&mut d, x, true));
    none(&mut d, "There are no discussions here.");
    d.close();
    d.next = cursor(&v, "search");
    Ok(d)
}

pub fn discussions(a: &Ask, full: &str) -> Res<Doc> {
    let mut vars = owner(full);
    vars["a"] = json!(a.next);
    let words = a.q("discussions_q").to_string();
    together!(
        r = info(a, full),
        cats = a.c.graphql(
            "query($o:String!,$r:String!){repository(owner:$o,name:$r){id discussionCategories(first:25){nodes{id name description emojiHTML}}}}",
            owner(full)
        ),
        list = if words.is_empty() {
            a.c.graphql(
                &format!("query($o:String!,$r:String!,$a:String){{repository(owner:$o,name:$r){{discussions(first:50,after:$a,orderBy:{{field:UPDATED_AT,direction:DESC}}){{pageInfo{{hasNextPage endCursor}} nodes{{{DISCUSSION}}}}}}}}}"),
                vars,
            )
            .map(|v| v.at("repository.discussions").clone())
        } else {
            a.c.graphql(
                &format!("query($q:String!,$a:String){{search(type:DISCUSSION,query:$q,first:50,after:$a){{pageInfo{{hasNextPage endCursor}} nodes{{...on Discussion{{{DISCUSSION}}}}}}}}}"),
                json!({ "q": format!("repo:{full} {words}"), "a": a.next }),
            )
            .map(|v| v.at("search").clone())
        }
    );
    let (r, cats, list) = (r?, cats?, list?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Discussions");
    d.act(
        'f',
        "Search discussions",
        Do::Form(Form {
            title: "Discussions".into(),
            fields: vec![field("discussions_q", "Words and filters (is:answered category:…)", Kind::Line).is(words.clone())],
            call: call("GET", format!("/{full}/discussions"), Value::Null, ""),
            edit: None,
            goes: true,
        }),
    );
    let kinds: Vec<(String, String)> =
        cats.a("repository.discussionCategories.nodes").iter().map(|x| (x.s("id").to_string(), x.s("name").to_string())).collect();
    if !kinds.is_empty() {
        d.act(
            'n',
            "New discussion",
            form(
                format!("New discussion in {full}"),
                vec![
                    field("/variables/i/categoryId", "Category", Kind::Pick(kinds.clone())).is(kinds[0].0.clone()).must(),
                    field("/variables/i/title", "Title", Kind::Line).must(),
                    field("/variables/i/body", "Text", Kind::Long).must(),
                ],
                mutate("createDiscussion", "CreateDiscussionInput", json!({ "repositoryId": cats.s("repository.id") }), "opened"),
            ),
        );
    }
    d.nav_head("Categories");
    d.nav(icon::TALK, "View all discussions", format!("/{full}/discussions"), words.is_empty());
    for (_, name) in &kinds {
        let q = format!("category:\"{name}\"");
        d.nav(icon::DOT, name.clone(), a.with("discussions_q", &q), words == q);
    }
    if a.next.is_none() {
        let words = if words.is_empty() { "Search all discussions" } else { &words };
        d.line(vec![button(format!("{} {words}", icon::SEARCH), "act:f")], if kinds.is_empty() { vec![] } else { vec![green("New discussion", "act:n")] });
        d.gap();
    }
    d.list(a.next.is_none(), vec![b("Discussions")], vec![grey("Sort by: Latest activity")]);
    list.a("nodes").iter().for_each(|x| discussion_row(&mut d, x, false));
    none(&mut d, "There are no matching discussions.");
    d.close();
    d.next = cursor(&json!({ "x": list }), "x");
    Ok(d)
}

pub fn discussion(a: &Ask, full: &str, n: &str) -> Res<Doc> {
    let mut vars = owner(full);
    vars["n"] = json!(n.parse::<i64>().unwrap_or(0));
    vars["a"] = json!(a.next);
    let who = "author{login avatarUrl __typename} authorAssociation createdAt url body bodyHTML reactionGroups{content viewerHasReacted reactors{totalCount}}";
    let ask = format!(
        "query($o:String!,$r:String!,$n:Int!,$a:String){{repository(owner:$o,name:$r){{discussion(number:$n){{id number title locked closed upvoteCount viewerHasUpvoted viewerDidAuthor isAnswered category{{name isAnswerable}} {who} comments(first:40,after:$a){{totalCount pageInfo{{hasNextPage endCursor}} nodes{{id isAnswer isMinimized minimizedReason upvoteCount viewerCanMarkAsAnswer {who} replies(first:40){{nodes{{id isMinimized minimizedReason {who}}}}}}}}}}}}}}}"
    );
    together!(r = info(a, full), v = a.c.graphql(&ask, vars));
    let (r, v) = (r?, v?);
    let x = v.at("repository.discussion");
    let mut d = Doc::new("");
    frame(&mut d, &r, "Discussions");
    d.title = format!("{full} · {}", x.s("title"));
    let id = x.s("id");
    if a.next.is_none() {
        let state = if x.b("closed") {
            badge(icon::X, "Closed", SOLID[1])
        } else if x.b("isAnswered") {
            badge(icon::CHECK, "Answered", SOLID[0])
        } else if x.b("category.isAnswerable") {
            c(format!(" {} Unanswered ", icon::TALK), GREY).on(BUTTON)
        } else {
            c(format!(" {} Open ", icon::TALK), GREY).on(BUTTON)
        };
        let mut words = super::who(x.at("author"));
        words.push(grey(format!(" started this conversation in {} • {}", x.s("category.name"), plural(x.n("comments.totalCount"), "comment"))));
        let up = c(format!(" ↑ {} ", x.n("upvoteCount")), if x.b("viewerHasUpvoted") { BLUE } else { WHITE }).on(BUTTON).to("act:U");
        top(
            &mut d,
            x,
            state,
            words,
            ("Discussions", format!("/{full}/discussions")),
            vec![up, t(" "), green("New discussion", format!("/{full}/discussions"))],
        );
        comment(&mut d, x, full, "", a, false);
        if let Some(i) = d.items.iter_mut().rev().find(|i| i.mark) {
            i.acts.retain(|a| !matches!(a.key, 'E' | 'X'));
        }
    }
    let add = |title: &str, more: Value| {
        let mut input = json!({ "discussionId": id });
        if let (Some(o), Some(m)) = (input.as_object_mut(), more.as_object()) {
            o.extend(m.clone());
        }
        form(title, vec![field("/variables/i/body", "Text", Kind::Long).must()], mutate("addDiscussionComment", "AddDiscussionCommentInput", input, "sent"))
    };
    d.act('c', "Comment", add("Comment", json!({})));
    let (name, kind, w) =
        if x.b("viewerHasUpvoted") { ("removeUpvote", "RemoveUpvoteInput", "Remove upvote") } else { ("addUpvote", "AddUpvoteInput", "Upvote") };
    d.act('U', w, Do::Call(mutate(name, kind, json!({ "subjectId": id }), "done")));
    if x.b("viewerDidAuthor") || r.b("permissions.triage") {
        d.act(
            'E',
            "Edit",
            form(
                "Edit discussion",
                vec![field("/variables/i/title", "Title", Kind::Line).is(x.s("title")).must(), field("/variables/i/body", "Text", Kind::Long).is(x.s("body"))],
                mutate("updateDiscussion", "UpdateDiscussionInput", json!({ "discussionId": id }), "changed"),
            ),
        );
        let (name, kind, w) = if x.b("closed") {
            ("reopenDiscussion", "ReopenDiscussionInput", "Reopen discussion")
        } else {
            ("closeDiscussion", "CloseDiscussionInput", "Close discussion")
        };
        d.act('x', w, Do::Call(mutate(name, kind, json!({ "discussionId": id }), "done")));
        d.act(
            'X',
            "Delete discussion",
            Do::Call(
                mutate("deleteDiscussion", "DeleteDiscussionInput", json!({ "id": id }), "deleted").ask("Delete this discussion for good?").then(Then::Back),
            ),
        );
    }
    let push = r.b("permissions.push");
    for m in x.a("comments.nodes") {
        let i = comment_open(&mut d, m, full, "graphql", a, push);
        d.items[i].acts.insert(0, act('r', "Reply", add("Reply", json!({ "replyToId": m.s("id") }))));
        if m.b("viewerCanMarkAsAnswer") || m.b("isAnswer") {
            let (name, kind, w) = if m.b("isAnswer") {
                ("unmarkDiscussionCommentAsAnswer", "UnmarkDiscussionCommentAsAnswerInput", "Unmark as answer")
            } else {
                ("markDiscussionCommentAsAnswer", "MarkDiscussionCommentAsAnswerInput", "Mark as answer")
            };
            d.items[i].acts.insert(1, act('v', w, Do::Call(mutate(name, kind, json!({ "id": m.s("id") }), "done"))));
        }
        if m.b("isAnswer") {
            d.blocks.push((Block::Row { left: vec![c(format!("{} Marked as answer", icon::CHECK), GREEN).bold()], right: vec![], indent: 0 }, Some(i)));
        }
        for y in m.a("replies.nodes") {
            comment(&mut d, y, full, "graphql", a, push);
        }
        d.free(Block::Close);
    }
    if !x.at("comments.pageInfo.hasNextPage").as_bool().unwrap_or(false) {
        let close = d.acts.iter().find(|a| a.key == 'x').map_or(String::new(), |a| a.label.clone());
        write_box(&mut d, &close);
    }
    d.next = cursor(x, "comments");
    Ok(d)
}

// ---------------------------------------------------------------- projects

const PROJECT: &str = "number title shortDescription closed public updatedAt url items{totalCount} owner{...on User{login} ...on Organization{login}}";

fn project_row(d: &mut Doc, p: &Value) {
    let org = p.s("url").contains("/orgs/");
    d.between();
    let right = if p.b("public") { vec![] } else { vec![pill("Private", GREY)] };
    d.row(
        format!("/{}/{}/projects/{}", if org { "orgs" } else { "users" }, p.s("owner.login"), p.n("number")),
        vec![ic(icon::TABLE, if p.b("closed") { PURPLE } else { GREEN }), b(p.s("title"))],
        right,
    );
    d.sub(vec![grey(format!("#{} updated {} • {} items  {}", p.n("number"), ago(p.s("updatedAt")), p.n("items.totalCount"), p.s("shortDescription")))]);
}

pub fn projects(a: &Ask, who: &str, org: bool) -> Res<Doc> {
    let kind = if org { "organization" } else { "user" };
    let v = a.c.graphql(&format!("query($l:String!,$a:String){{{kind}(login:$l){{id projectsV2(first:50,after:$a,orderBy:{{field:UPDATED_AT,direction:DESC}}){{pageInfo{{hasNextPage endCursor}} nodes{{{PROJECT}}}}}}}}}"), json!({ "l": who, "a": a.next }))?;
    let mut d = Doc::new(format!("Projects of {who}"));
    let may = org || who.eq_ignore_ascii_case(&a.c.me);
    if may {
        let made = mutate("createProjectV2", "CreateProjectV2Input", json!({ "ownerId": v.s(&format!("{kind}.id")) }), "made");
        d.act('n', "New project", form("New project", vec![field("/variables/i/title", "Title", Kind::Line).must()], made));
    }
    d.list(a.next.is_none(), vec![ic(icon::TABLE, GREY), b("Projects")], if may { vec![c("New project", BLUE).to("act:n")] } else { vec![] });
    v.a(&format!("{kind}.projectsV2.nodes")).iter().for_each(|p| project_row(&mut d, p));
    none(&mut d, "There aren't any projects yet.");
    d.close();
    d.next = cursor(&v, &format!("{kind}.projectsV2"));
    Ok(d)
}

pub fn repo_projects(a: &Ask, full: &str) -> Res<Doc> {
    together!(
        r = info(a, full),
        v = a.c.graphql(&format!("query($o:String!,$r:String!){{repository(owner:$o,name:$r){{projectsV2(first:50){{nodes{{{PROJECT}}}}}}}}}"), owner(full))
    );
    let (r, v) = (r?, v?);
    let mut d = Doc::new("");
    frame(&mut d, &r, "Projects");
    d.name("Projects", vec![]);
    d.plain_box();
    v.a("repository.projectsV2.nodes").iter().for_each(|p| project_row(&mut d, p));
    none(&mut d, "There are no projects linked to this repository.");
    d.close();
    Ok(d)
}

/// A project's items under the values of its Status.
pub fn project(a: &Ask, who: &str, n: &str, org: bool) -> Res<Doc> {
    let kind = if org { "organization" } else { "user" };
    let item = "id type fieldValueByName(name:\"Status\"){...on ProjectV2ItemFieldSingleSelectValue{name optionId}} content{__typename ...on Issue{number title state stateReason repository{nameWithOwner} assignees(first:3){nodes{login}}} ...on PullRequest{number title state isDraft repository{nameWithOwner} assignees(first:3){nodes{login}}} ...on DraftIssue{title body}}";
    let v = a.c.graphql(
        &format!("query($l:String!,$n:Int!,$a:String){{{kind}(login:$l){{projectV2(number:$n){{id title shortDescription readme closed field(name:\"Status\"){{...on ProjectV2SingleSelectField{{id options{{id name color}}}}}} items(first:100,after:$a){{totalCount pageInfo{{hasNextPage endCursor}} nodes{{{item}}}}}}}}}}}"),
        json!({ "l": who, "n": n.parse::<i64>().unwrap_or(0), "a": a.next }),
    )?;
    let p = v.at(&format!("{kind}.projectV2"));
    let id = p.s("id");
    let mut d = Doc::new(p.s("title"));
    if a.next.is_none() {
        let state = if p.b("closed") { pill("Closed", PURPLE) } else { t("") };
        d.line(vec![ic(icon::TABLE, GREY), b(p.s("title")), t("  "), state], vec![button("Edit", "act:E"), t(" "), green("Add item", "act:a")]);
        if !p.s("shortDescription").is_empty() {
            d.say(vec![grey(p.s("shortDescription"))]);
        }
        if !p.s("readme").is_empty() {
            markdown(&mut d, p.s("readme"), &Base::default(), None);
        }
    }
    d.act(
        'n',
        "New draft issue",
        form(
            "New draft issue",
            vec![field("/variables/i/title", "Title", Kind::Line).must(), field("/variables/i/body", "Text", Kind::Long)],
            mutate("addProjectV2DraftIssue", "AddProjectV2DraftIssueInput", json!({ "projectId": id }), "added"),
        ),
    );
    d.act(
        'a',
        "Add item",
        form(
            "Add item",
            vec![field("{address}", "An issue or pull request: its address or owner/repo#1", Kind::Line).must()],
            call("PROJECTADD", id, json!({}), "added"),
        ),
    );
    d.act(
        'E',
        "Settings",
        form(
            "Edit the project",
            vec![
                field("/variables/i/title", "Title", Kind::Line).is(p.s("title")).must(),
                field("/variables/i/shortDescription", "Description", Kind::Line).is(p.s("shortDescription")),
                field("/variables/i/readme", "README", Kind::Long).is(p.s("readme")),
                field("/variables/i/closed", "Closed", Kind::Bool).is(p.b("closed").to_string()),
            ],
            mutate("updateProjectV2", "UpdateProjectV2Input", json!({ "projectId": id }), "changed"),
        ),
    );
    let options = p.a("field.options");
    let mut groups: Vec<(String, String)> = options.iter().map(|o| (o.s("id").to_string(), o.s("name").to_string())).collect();
    groups.insert(0, (String::new(), "No Status".into()));
    for (key, name) in &groups {
        let items: Vec<&Value> = p.a("items.nodes").iter().filter(|x| x.s("fieldValueByName.optionId") == key).collect();
        if items.is_empty() {
            continue;
        }
        d.gap();
        let color = options.iter().find(|o| o.s("id") == key).map_or(GREY, |o| match o.s("color") {
            "GREEN" => GREEN,
            "RED" | "PINK" => RED,
            "PURPLE" => PURPLE,
            "BLUE" => BLUE,
            "YELLOW" => YELLOW,
            "ORANGE" => ORANGE,
            _ => GREY,
        });
        d.open(vec![c("● ", color), b(name.clone()), t("  "), count(&items.len().to_string())], vec![]);
        for x in items {
            let y = x.at("content");
            let people: Vec<&str> = y.a("assignees.nodes").iter().map(|u| u.s("login")).collect();
            let repo = y.s("repository.nameWithOwner");
            let go = match y.s("__typename") {
                "Issue" => format!("/{repo}/issues/{}", y.n("number")),
                "PullRequest" => format!("/{repo}/pull/{}", y.n("number")),
                _ => String::new(),
            };
            let m = if go.is_empty() { ic(icon::DRAFT, GREY) } else { mark(y) };
            let right = if go.is_empty() { String::new() } else { format!("{repo}#{}  {}", y.n("number"), people.join(", ")) };
            d.row(go, vec![m, t(y.s("title"))], vec![grey(right)]);
            if !options.is_empty() {
                let to = options
                    .iter()
                    .map(|o| {
                        act(
                            ' ',
                            o.s("name"),
                            Do::Call(mutate(
                                "updateProjectV2ItemFieldValue",
                                "UpdateProjectV2ItemFieldValueInput",
                                json!({ "projectId": id, "itemId": x.s("id"), "fieldId": p.s("field.id"), "value": { "singleSelectOptionId": o.s("id") } }),
                                format!("moved to {}", o.s("name")),
                            )),
                        )
                    })
                    .collect();
                d.act_here('m', "Move to", Do::Menu(to));
            }
            d.act_here(
                'X',
                "Remove from project",
                Do::Call(
                    mutate("deleteProjectV2Item", "DeleteProjectV2ItemInput", json!({ "projectId": id, "itemId": x.s("id") }), "taken off")
                        .ask("Remove it from the project?"),
                ),
            );
        }
        d.close();
    }
    d.next = cursor(p, "items");
    Ok(d)
}
