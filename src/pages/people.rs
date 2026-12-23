//! People, organizations, stars and gists.

use super::*;
use crate::code;
use crate::md::{Base, markdown};

pub fn stars(a: &Ask, who: &str) -> Res<Doc> {
    let mut d = Doc::new(format!("{who} · Stars"));
    let sort = a.q("sort").to_string();
    d.tab("Recently starred", a.with("sort", ""), "", sort.is_empty());
    d.tab("Recently active", a.with("sort", "updated"), "", sort == "updated");
    let lead = if who == &*a.c.me { "user/starred".to_string() } else { format!("users/{who}/starred") };
    let (v, next) = a.c.list(a.next.unwrap_or(&format!("{lead}?per_page=60&sort={}", if sort.is_empty() { "created" } else { &sort })))?;
    v.as_array().into_iter().flatten().for_each(|r| repo_row(&mut d, r, false));
    none(&mut d, "There are no stars yet.");
    d.next = next;
    Ok(d)
}

fn list_of(a: &Ask, d: &mut Doc, api: &str) -> Res<()> {
    let (v, next) = a.c.list(a.next.unwrap_or(&format!("{api}?per_page=60")))?;
    v.as_array().into_iter().flatten().for_each(|u| user_row(d, u));
    none(d, "There is nobody here.");
    d.next = next;
    Ok(())
}

/// A year of days as the web's squares: weeks across, weekdays down, two
/// days in a cell so that a year fits a narrow window.
fn calendar(d: &mut Doc, v: &Value) {
    let weeks = v.a("weeks");
    if weeks.is_empty() {
        return;
    }
    d.gap();
    d.line(vec![t(format!("{} contributions in the last year", many(v.n("totalContributions"))))], vec![]);
    d.plain_box();
    let mut months = String::new();
    let mut last = "";
    for w in weeks {
        let m = w.s("contributionDays.0.date").get(5..7).unwrap_or("");
        let name = ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][m.parse::<usize>().unwrap_or(0).min(12)];
        if m != last {
            last = m;
            months.push_str(name);
        }
        let col = weeks.iter().position(|x| std::ptr::eq(x, w)).unwrap_or(0) + 1;
        while months.chars().count() < col {
            months.push(' ');
        }
    }
    // (a first month of a week or two leaves no room for its name)
    if months.get(3..4).is_some_and(|x| x != " ") {
        months.replace_range(..3, "   ");
    }
    d.free(Block::Raw { gutter: vec![t("     ")], spans: vec![grey(months)], bg: None, indent: 0 });
    let color = |w: &Value, day: i64| {
        let x = w.a("contributionDays").iter().find(|x| x.n("weekday") == day)?;
        Some(match x.s("contributionLevel") {
            "FIRST_QUARTILE" => [14, 68, 41],
            "SECOND_QUARTILE" => [0, 109, 50],
            "THIRD_QUARTILE" => [38, 166, 65],
            "FOURTH_QUARTILE" => [57, 211, 83],
            _ => [33, 38, 45],
        })
    };
    for (i, name) in ["Mon  ", "Wed  ", "Fri  ", "     "].into_iter().enumerate() {
        let day = i as i64 * 2;
        let row = weeks.iter().map(|w| match (color(w, day), color(w, day + 1)) {
            (Some(a), Some(b)) => c("▀", a).on(b),
            (Some(a), None) => c("▀", a),
            (None, Some(b)) => c("▄", b),
            (None, None) => t(" "),
        });
        d.free(Block::Raw { gutter: vec![grey(name)], spans: row.collect(), bg: None, indent: 0 });
    }
    let mut key = vec![grey("Less ")];
    for x in [[33, 38, 45], [14, 68, 41], [0, 109, 50], [38, 166, 65], [57, 211, 83]] {
        key.extend([c("■", x), t(" ")]);
    }
    key.push(grey("More"));
    d.line(vec![], key);
    d.close();
}

/// The person beside their pages: face, name, and what they say of themselves.
fn card(d: &mut Doc, u: &Value, x: &Value, me: bool, follows: bool) {
    let login = u.s("login");
    d.aside = true;
    d.side_left = true;
    d.side_first = true;
    d.item(Item { go: Some(format!("/{login}")), ..Item::default() });
    d.put(Block::Side { src: face(u).replace("s=80", "s=460"), cols: 24, rows: 12, body: vec![] });
    d.gap();
    d.line(vec![b(if u.s("name").is_empty() { login } else { u.s("name") })], vec![]);
    d.line(vec![grey(login)], vec![]);
    if !x.s("status.message").is_empty() {
        d.say(vec![grey(format!("{} {}", icon::SMILE, x.s("status.message")))]);
    }
    d.gap();
    if !u.s("bio").is_empty() {
        d.say(vec![t(u.s("bio"))]);
        d.gap();
    }
    if me {
        d.line(vec![button("Edit profile", "act:E")], vec![]);
    } else {
        d.line(vec![button(if follows { "Unfollow" } else { "Follow" }, "act:w")], vec![]);
    }
    d.gap();
    d.line(
        vec![
            ic(icon::PEOPLE, GREY),
            b(many(u.n("followers"))).to(format!("/{login}?tab=followers")),
            grey(" followers · ").to(format!("/{login}?tab=followers")),
            b(many(u.n("following"))).to(format!("/{login}?tab=following")),
            grey(" following").to(format!("/{login}?tab=following")),
        ],
        vec![],
    );
    d.gap();
    for (i, w) in [(icon::ORG, u.s("company")), (icon::PLACE, u.s("location")), (icon::MAIL, u.s("email"))] {
        if !w.is_empty() {
            d.line(vec![ic(i, GREY), t(w)], vec![]);
        }
    }
    if !u.s("blog").is_empty() {
        let site = if u.s("blog").contains("://") { u.s("blog").to_string() } else { format!("https://{}", u.s("blog")) };
        d.row(site, vec![ic(icon::LINK, GREY), c(u.s("blog").trim_start_matches("https://").trim_end_matches('/'), BLUE)], vec![]);
    }
    for s in x.a("socialAccounts.nodes") {
        d.row(s.s("url"), vec![ic(icon::LINK, GREY), c(s.s("displayName").trim_start_matches("https://").trim_end_matches('/'), BLUE)], vec![]);
    }
    if !u.s("created_at").is_empty() {
        d.line(vec![ic(icon::CLOCK, GREY), grey(format!("Joined {}", date(u.s("created_at"))))], vec![]);
    }
    let orgs = x.a("organizations.nodes");
    if !orgs.is_empty() {
        d.part("Organizations", vec![]);
        d.gap();
        let menu = orgs.iter().map(|o| act(' ', o.s("login"), Do::Go(format!("/{}", o.s("login"))))).collect();
        d.item(Item { acts: vec![act('\n', "Organizations", Do::Menu(menu))], ..Item::default() });
        // (their squares are not cut round)
        let square = |o: &Value| face(o).replace("#round", "");
        for some in orgs.chunks(8) {
            d.put(Block::Row { left: some.iter().flat_map(|o| [mug(&square(o), format!("/{}", o.s("login"))), t("  ")]).collect(), right: vec![], indent: 0 });
        }
    }
    d.aside = false;
}

/// Pinned repositories: two cards in a line.
fn pinned(d: &mut Doc, pins: &[Value]) {
    if pins.is_empty() {
        return;
    }
    d.gap();
    d.line(vec![t("Pinned")], vec![]);
    let cardof = |p: &Value| {
        let (go, body) = if p.s("nameWithOwner").is_empty() {
            let row = |s: Vec<Span>| Block::Row { left: s, right: vec![], indent: 0 };
            (route_of(p.s("url")).unwrap_or_default(), vec![row(vec![ic(icon::GIST, GREY), c("Gist", BLUE).bold()]), row(vec![grey(p.s("description"))])])
        } else {
            let mut all = repo_card(p, true);
            all.truncate(5);
            (format!("/{}", p.s("nameWithOwner")), all)
        };
        let mut b = vec![Block::Open { head: false, color: FAINT }];
        b.extend(body);
        b.push(Block::Close);
        (go, b)
    };
    for two in pins.chunks(2) {
        let (go, left) = cardof(&two[0]);
        d.item(Item { go: Some(go), ..Item::default() });
        let first = d.items.len() - 1;
        let (right, item) = two.get(1).map_or((vec![], None), |p| {
            let (go, right) = cardof(p);
            d.item(Item { go: Some(go), ..Item::default() });
            (right, Some(first + 1))
        });
        d.blocks.push((Block::Pair { left, right, item }, Some(first)));
    }
}

pub fn person(a: &Ask, who: &str) -> Res<Doc> {
    // (its account answers to this name only)
    let who = if who.eq_ignore_ascii_case("copilot") { "copilot-swe-agent[bot]" } else { who };
    let tab = a.q("tab").to_string();
    let frag = "...r";
    let c_ = a.c;
    if tab.is_empty() || tab == "overview" {
        together!(
            u = c_.get(&format!("users/{who}")),
            v = c_.graphql(
                &format!("query($l:String!){{user(login:$l){{socialAccounts(first:10){{nodes{{displayName url}}}} pinnedItems(first:6){{nodes{{{frag} ...on Gist{{name description url}}}}}} repositoriesContributedTo(first:1){{totalCount}} status{{message emojiHTML}} organizations(first:20){{nodes{{login name avatarUrl}}}} starredRepositories{{totalCount}} contributionsCollection{{contributionCalendar{{totalContributions weeks{{contributionDays{{date weekday contributionLevel}}}}}}}}}}}} {REPO}"),
                json!({ "l": who })
            ),
            readme = maybe(c_.get(&format!("repos/{who}/{who}/readme"))),
            html = c_.raw(&format!("repos/{who}/{who}/readme"), "application/vnd.github.html+json"),
            follows = Ok(c_.is(&format!("user/following/{who}"))),
            feed = maybe(c_.get(&format!("users/{who}/events/public?per_page=20"))),
        );
        let u = u?;
        if u.s("type") == "Organization" {
            return org(a, who);
        }
        let v = v.unwrap_or_default();
        let x = v.at("user");
        let mut d = Doc::new("");
        head(&mut d, a, &u, who, "");
        let me = u.s("login") == &*c_.me;
        let follows = follows?;
        card(&mut d, &u, x, me, follows);
        if me {
            let f = |k: &str, w: &str| field(format!("/{k}"), w, Kind::Line).is(u.s(k));
            d.act(
                'E',
                "Edit profile",
                form(
                    "Edit profile",
                    vec![
                        f("name", "Name"),
                        f("bio", "Bio"),
                        f("company", "Company"),
                        f("location", "Location"),
                        f("blog", "Website"),
                        f("twitter_username", "X"),
                        field("/hireable", "Available for hire", Kind::Bool).is(u.b("hireable").to_string()),
                    ],
                    call("PATCH", "user", json!({}), "changed"),
                ),
            );
            d.act(
                'T',
                "Set status",
                form(
                    "Edit status",
                    vec![
                        field("/variables/i/message", "What's happening", Kind::Line).is(x.s("status.message")),
                        field("/variables/i/limitedAvailability", "Busy", Kind::Bool).is("false"),
                    ],
                    mutate("changeUserStatus", "ChangeUserStatusInput", json!({}), "set"),
                ),
            );
        } else {
            let api = format!("user/following/{who}");
            if follows {
                d.act('w', "Unfollow", Do::Call(call("DELETE", api, Value::Null, format!("unfollowed {who}"))));
            } else {
                d.act('w', "Follow", Do::Call(call("PUT", api, Value::Null, format!("following {who}"))));
            }
            d.act(
                'B',
                "Block or report",
                Do::Menu(vec![
                    act(
                        'b',
                        "block",
                        Do::Call(call("PUT", format!("user/blocks/{who}"), Value::Null, format!("{who} is blocked")).ask(format!("Block {who}?"))),
                    ),
                    act('u', "unblock", Do::Call(call("DELETE", format!("user/blocks/{who}"), Value::Null, format!("{who} is unblocked")))),
                ]),
            );
        }
        let readme = readme.unwrap_or_default();
        if !readme.is_null() {
            d.open(vec![grey(format!("{who} / ")), b("README"), grey(".md")], vec![]);
            markdown(
                &mut d,
                &repo::decode(readme.s("content")),
                &Base {
                    repo: format!("{who}/{who}"),
                    branch: "HEAD".into(),
                    html: String::from_utf8_lossy(&html.unwrap_or_default()).into_owned(),
                    ..Base::default()
                },
                None,
            );
            d.close();
        }
        pinned(&mut d, x.a("pinnedItems.nodes"));
        calendar(&mut d, x.at("contributionsCollection.contributionCalendar"));
        let feed = feed.unwrap_or_default();
        if feed.as_array().is_some_and(|f| !f.is_empty()) {
            d.gap();
            d.line(vec![t("Contribution activity")], vec![]);
            d.gap();
            events(&mut d, &feed);
        }
        return Ok(d);
    }
    together!(
        u = c_.soft(&format!("users/{who}")),
        x = c_.soft_graphql(
            "query($l:String!){user(login:$l){socialAccounts(first:10){nodes{displayName url}} status{message} viewerIsFollowing organizations(first:20){nodes{login name avatarUrl}}}}",
            json!({ "l": who })
        ),
    );
    let u = u?;
    if u.s("type") == "Organization" {
        return org(a, who);
    }
    let x = x.unwrap_or_default();
    let mut d = Doc::new("");
    if a.next.is_none() && !matches!(tab.as_str(), "packages" | "gists") {
        let me = u.s("login") == &*c_.me;
        let follows = x.b("user.viewerIsFollowing");
        card(&mut d, &u, x.at("user"), me, follows);
        if !me {
            let api = format!("user/following/{who}");
            let (m, w, done) = if follows { ("DELETE", "Unfollow", format!("unfollowed {who}")) } else { ("PUT", "Follow", format!("following {who}")) };
            d.act('w', w, Do::Call(call(m, api, Value::Null, done)));
        } else {
            d.act('E', "Edit profile", Do::Go(format!("/{who}")));
        }
    }
    match tab.as_str() {
        "repositories" => {
            let q = a.q("q").to_string();
            let sort = if a.q("sort").is_empty() { "updated" } else { a.q("sort") };
            let v = c_.graphql(
                &format!("query($q:String!,$a:String){{search(type:REPOSITORY,query:$q,first:60,after:$a){{pageInfo{{hasNextPage endCursor}} nodes{{{frag}}}}}}} {REPO}"),
                json!({ "q": format!("user:{who} fork:true {q} sort:{sort}-desc"), "a": a.next }),
            )?;
            head(&mut d, a, &u, who, "repositories");
            d.act(
                'f',
                "Find a repository",
                Do::Form(Form {
                    title: "Find a repository".into(),
                    fields: vec![
                        field("tab", "", Kind::Line).is("repositories"),
                        field("q", "Words and filters (language:rust …)", Kind::Line).is(q),
                        field("sort", "Sort", pick(&[("updated", "Last updated"), ("stars", "Stars")])).is(sort),
                    ],
                    call: call("GET", format!("/{who}"), Value::Null, ""),
                    edit: None,
                    goes: true,
                }),
            );
            if a.next.is_none() {
                d.line(vec![button(format!("{} Find a repository…", icon::SEARCH), "act:f")], vec![button(format!("Sort {}", icon::DOWN), "act:f")]);
                d.free(Block::Rule);
            }
            v.a("search.nodes").iter().for_each(|r| repo_row(&mut d, r, true));
            if v.a("search.nodes").is_empty() {
                d.say(vec![grey("There are no matching repositories.")]);
            }
            d.next = cursor(&v, "search");
        }
        "stars" => {
            let s = stars(a, who)?;
            head(&mut d, a, &u, who, "stars");
            d.append(s);
        }
        "followers" | "following" => {
            head(&mut d, a, &u, who, &tab);
            list_of(a, &mut d, &format!("users/{who}/{tab}"))?;
        }
        "projects" => {
            let p = talk::projects(a, who, false)?;
            head(&mut d, a, &u, who, "projects");
            d.acts.extend(p.acts.iter().cloned());
            d.append(p);
        }
        "packages" => return actions::packages(a, who),
        "gists" => return gists(a, who),
        _ => return Ok(elsewhere(a.route)),
    }
    Ok(d)
}

fn head(d: &mut Doc, a: &Ask, u: &Value, who: &str, tab: &str) {
    d.title = u.s("login").to_string();
    let at = |t: &str| format!("/{who}?tab={t}");
    let n = |k: &str| many(u.n(k));
    d.tab("Overview", format!("/{who}"), "", tab.is_empty());
    d.tab("Repositories", at("repositories"), n("public_repos"), tab == "repositories");
    d.tab("Stars", at("stars"), "", tab == "stars");
    d.tab("Followers", at("followers"), n("followers"), tab == "followers");
    d.tab("Following", at("following"), n("following"), tab == "following");
    d.tab("Projects", at("projects"), "", tab == "projects");
    d.tab("Packages", at("packages"), "", false);
    d.tab("Gists", format!("/gists/{who}"), n("public_gists"), false);
    let _ = a;
}

pub fn orgs(a: &Ask) -> Res<Doc> {
    let mut d = Doc::new("Organizations");
    let (v, next) = a.c.list(a.next.unwrap_or("user/orgs?per_page=100"))?;
    d.name("Organizations", vec![]);
    d.plain_box();
    v.as_array().into_iter().flatten().for_each(|o| user_row(&mut d, o));
    none(&mut d, "You are not a member of any organizations.");
    d.close();
    d.next = next;
    Ok(d)
}

pub fn org(a: &Ask, who: &str) -> Res<Doc> {
    let c_ = a.c;
    let p: Vec<&str> = a.path.iter().map(String::as_str).collect();
    let tab = if p.first() == Some(&"orgs") { p.get(2).copied().unwrap_or("") } else { a.q("tab") };
    let front = matches!(tab, "" | "overview") && a.next.is_none();
    together!(
        o = c_.soft(&format!("orgs/{who}")),
        readme = maybe(if front { c_.get(&format!("repos/{who}/.github/contents/profile/README.md")) } else { Ok(Value::Null) }),
        html = if front { c_.raw(&format!("repos/{who}/.github/contents/profile/README.md"), "application/vnd.github.html+json") } else { Ok(vec![]) },
        x = if front {
            c_.soft_graphql(
                &format!("query($l:String!){{organization(login:$l){{pinnedItems(first:6){{nodes{{...r ...on Gist{{name description url}}}}}} membersWithRole(first:24){{totalCount nodes{{login avatarUrl}}}} viewerIsFollowing isVerified}}}} {REPO}"),
                json!({ "l": who }),
            )
        } else {
            Ok(Value::Null)
        }
    );
    let (o, x) = (o?, x.unwrap_or_default());
    let mut d = Doc::new(o.s("login"));
    let at = |t: &str| format!("/orgs/{who}/{t}");
    let tab = match tab {
        "overview" => "",
        t => t,
    };
    for (k, name, to) in [
        ("", "Overview", format!("/{who}")),
        ("repositories", "Repositories", at("repositories")),
        ("people", "People", at("people")),
        ("teams", "Teams", at("teams")),
        ("projects", "Projects", at("projects")),
        ("discussions", "Discussions", at("discussions")),
        ("packages", "Packages", at("packages")),
        ("invitations", "Invitations", at("invitations")),
    ] {
        d.tab(name, to, if k == "repositories" { many(o.n("public_repos") + o.n("total_private_repos")) } else { String::new() }, k == tab);
    }
    let admin = !o.at("billing_email").is_null();
    match tab {
        "" | "repositories" => {
            if front {
                let mut body = vec![Block::Row {
                    left: vec![
                        b(if o.s("name").is_empty() { who } else { o.s("name") }),
                        if x.b("organization.isVerified") { c(format!("  {} Verified", icon::VERIFIED), GREEN) } else { t("") },
                    ],
                    right: vec![button("Follow", "act:w")],
                    indent: 0,
                }];
                body.push(Block::Text { spans: vec![grey(o.s("description"))], indent: 0, hang: 0, bars: 0, mid: false });
                let mut facts = vec![ic(icon::PEOPLE, GREY), b(many(o.n("followers"))), grey(" followers   ")];
                if !o.s("location").is_empty() {
                    facts.extend([ic(icon::PLACE, GREY), grey(format!("{}   ", o.s("location")))]);
                }
                if !o.s("blog").is_empty() {
                    facts.extend([ic(icon::LINK, GREY), c(o.s("blog").trim_start_matches("https://"), BLUE).to(o.s("blog"))]);
                }
                body.push(Block::Row { left: facts, right: vec![], indent: 0 });
                d.item(Item { go: Some(o.s("blog").to_string()).filter(|b| !b.is_empty()), ..Item::default() });
                d.put(Block::Side { src: face(&o).replace("#round", "").replace("s=80", "s=200"), cols: 10, rows: 5, body });
                let readme = readme.unwrap_or_default();
                if !readme.is_null() {
                    d.gap();
                    d.open(vec![b("README"), grey(".md")], vec![]);
                    let base = Base {
                        repo: format!("{who}/.github"),
                        branch: "HEAD".into(),
                        dir: "profile".into(),
                        html: String::from_utf8_lossy(&html.unwrap_or_default()).into_owned(),
                    };
                    markdown(&mut d, &repo::decode(readme.s("content")), &base, None);
                    d.close();
                }
                pinned(&mut d, x.a("organization.pinnedItems.nodes"));
                d.gap();
                let people = x.a("organization.membersWithRole.nodes");
                if !people.is_empty() {
                    d.aside = true;
                    d.part("People", vec![count(&many(x.n("organization.membersWithRole.totalCount")))]);
                    d.gap();
                    let menu = people.iter().map(|u| act(' ', u.s("login"), Do::Go(format!("/{}", u.s("login"))))).collect();
                    d.item(Item { acts: vec![act('\n', "People", Do::Menu(menu))], ..Item::default() });
                    for some in people.chunks(8) {
                        d.put(Block::Row {
                            left: some.iter().flat_map(|u| [mug(&face(u), format!("/{}", u.s("login"))), t(" ")]).collect(),
                            right: vec![],
                            indent: 0,
                        });
                    }
                    d.row(at("people"), vec![c("View all", BLUE)], vec![]);
                    d.aside = false;
                }
            }
            if a.next.is_none() {
                d.line(vec![b("Repositories")], if admin { vec![green(format!("{} New", icon::REPO), "act:n")] } else { vec![] });
                d.free(Block::Rule);
                d.before = d.items.len();
            }
            let (v, next) = c_.list(a.next.unwrap_or(&format!("orgs/{who}/repos?per_page=60&sort=pushed")))?;
            v.as_array().into_iter().flatten().for_each(|r| repo_row(&mut d, r, true));
            none(&mut d, "This organization has no repositories.");
            d.next = next;
            // (GitHub tells only members what members may do)
            if !o.at("members_can_create_repositories").is_null() {
                d.act('n', "New repository", repo::new_form(who));
            }
            d.act('w', "Follow", Do::Call(call("PUT", format!("user/following/{who}"), Value::Null, format!("following {who}"))));
            if admin {
                let f = |k: &str, w: &str| field(format!("/{k}"), w, Kind::Line).is(o.s(k));
                d.act(
                    'E',
                    "Edit organization",
                    form(
                        "Organization",
                        vec![f("name", "Name"), f("description", "Description"), f("blog", "Website"), f("location", "Location"), f("email", "Email")],
                        call("PATCH", format!("orgs/{who}"), json!({}), "changed"),
                    ),
                );
            }
        }
        "people" => {
            list_of(a, &mut d, &format!("orgs/{who}/members"))?;
            if admin {
                d.act(
                    'n',
                    "Invite member",
                    form(
                        "Invite",
                        vec![
                            field("{who}", "Login", Kind::Line).must(),
                            field("/role", "Role", pick(&[("member", "Member"), ("admin", "Owner")])).is("member"),
                        ],
                        call("PUT", format!("orgs/{who}/memberships/{{who}}"), json!({}), "invited"),
                    ),
                );
                for i in &mut d.items {
                    let u = i.go.clone().unwrap_or_default();
                    let u = u.trim_start_matches('/');
                    i.acts.push(act(
                        'O',
                        "Change role to owner",
                        Do::Call(
                            call("PUT", format!("orgs/{who}/memberships/{u}"), json!({ "role": "admin" }), "an owner now")
                                .ask(format!("Make {u} an owner of {who}?")),
                        ),
                    ));
                    i.acts.push(act(
                        'm',
                        "Change role to member",
                        Do::Call(call("PUT", format!("orgs/{who}/memberships/{u}"), json!({ "role": "member" }), "a member now")),
                    ));
                    i.acts.push(act(
                        'X',
                        "Remove from organization",
                        Do::Call(call("DELETE", format!("orgs/{who}/memberships/{u}"), Value::Null, "removed").ask(format!("Remove {u} from {who}?"))),
                    ));
                }
            }
        }
        "teams" if p.len() > 3 => {
            let team = p[3];
            d.title = format!("{who} · {team}");
            together!(
                m = c_.list(&format!("orgs/{who}/teams/{team}/members?per_page=100")),
                r = c_.list(&format!("orgs/{who}/teams/{team}/repos?per_page=100"))
            );
            d.gap();
            d.line(vec![b("Members")], vec![]);
            for u in m?.0.as_array().into_iter().flatten() {
                user_row(&mut d, u);
                d.act_here(
                    'X',
                    "remove from the team",
                    Do::Call(
                        call("DELETE", format!("orgs/{who}/teams/{team}/memberships/{}", u.s("login")), Value::Null, "removed")
                            .ask(format!("Remove {}?", u.s("login"))),
                    ),
                );
            }
            d.gap();
            d.line(vec![b("Repositories")], vec![]);
            r?.0.as_array().into_iter().flatten().for_each(|x| repo_row(&mut d, x, true));
            d.act(
                'n',
                "Add a member",
                form(
                    "Add",
                    vec![
                        field("{who}", "Login", Kind::Line).must(),
                        field("/role", "Role", pick(&[("member", "Member"), ("maintainer", "Maintainer")])).is("member"),
                    ],
                    call("PUT", format!("orgs/{who}/teams/{team}/memberships/{{who}}"), json!({}), "added"),
                ),
            );
        }
        "teams" => {
            let (v, next) = c_.list(a.next.unwrap_or(&format!("orgs/{who}/teams?per_page=100")))?;
            for x in v.as_array().into_iter().flatten() {
                d.row(at(&format!("teams/{}", x.s("slug"))), vec![b(x.s("name")), grey(format!("  {}", x.s("description")))], vec![grey(x.s("privacy"))]);
                d.act_here(
                    'X',
                    "delete",
                    Do::Call(
                        call("DELETE", format!("orgs/{who}/teams/{}", x.s("slug")), Value::Null, "deleted").ask(format!("Delete the team {}?", x.s("name"))),
                    ),
                );
            }
            d.act(
                'n',
                "new team",
                form(
                    "New team",
                    vec![
                        field("/name", "Name", Kind::Line).must(),
                        field("/description", "Description", Kind::Line),
                        field("/privacy", "Visibility", pick(&[("closed", "Visible"), ("secret", "Secret")])).is("closed"),
                    ],
                    call("POST", format!("orgs/{who}/teams"), json!({}), "made"),
                ),
            );
            none(&mut d, "This organization has no teams.");
            d.next = next;
        }
        "projects" if p.len() > 3 => return talk::project(a, who, p[3], true),
        "projects" => {
            let x = talk::projects(a, who, true)?;
            d.acts = x.acts.clone();
            d.append(x);
        }
        "packages" => return actions::packages(a, who),
        "invitations" => {
            let (v, next) = c_.list(a.next.unwrap_or(&format!("orgs/{who}/invitations?per_page=100")))?;
            for x in v.as_array().into_iter().flatten() {
                d.with(
                    vec![act('X', "Cancel invitation", Do::Call(call("DELETE", format!("orgs/{who}/invitations/{}", x.n("id")), Value::Null, "taken back")))],
                    vec![b(format!("{}{}", x.s("login"), x.s("email"))), grey(format!("  as {}", x.s("role")))],
                    vec![grey(ago(x.s("created_at")))],
                );
            }
            none(&mut d, "There are no pending invitations.");
            d.next = next;
        }
        _ => return Ok(elsewhere(a.route)),
    }
    Ok(d)
}

// ---------------------------------------------------------------- gists

pub fn gist_form() -> Do {
    form(
        "New gist",
        vec![
            field("/description", "Description", Kind::Line),
            field("{file}", "File name", Kind::Line).is("note.md").must(),
            field("{content}", "Content (ctrl-e: editor)", Kind::Long).must(),
            field("/public", "Public", Kind::Bool).is("false"),
        ],
        call("GISTNEW", "gists", json!({}), "made").then(Then::GoTo("html_url")),
    )
}

pub fn gists(a: &Ask, who: &str) -> Res<Doc> {
    let me = who.is_empty() || who == &*a.c.me;
    let mut d = Doc::new(if me { "Gists".into() } else { format!("{who} · Gists") });
    let starred = a.q("starred") == "1";
    if me {
        d.tab("All gists", "/gists", "", !starred);
        d.tab("Starred", "/gists?starred=1", "", starred);
    }
    let at = if starred {
        "gists/starred?per_page=60".to_string()
    } else if me {
        "gists?per_page=60".into()
    } else {
        format!("users/{who}/gists?per_page=60")
    };
    let (v, next) = a.c.list(a.next.unwrap_or(&at))?;
    d.act('n', "New gist", gist_form());
    if a.next.is_none() {
        d.name("Gists", vec![green("New gist", "act:n")]);
    }
    d.before = d.items.len();
    let who_ = super::who;
    for g in v.as_array().into_iter().flatten() {
        let first = g.at("files").as_object().and_then(|f| f.values().next()).cloned().unwrap_or_default();
        let n = g.at("files").as_object().map_or(0, serde_json::Map::len);
        d.between();
        let mut left = who_(g.at("owner"));
        left.extend([grey(" / "), c(first.s("filename"), BLUE).bold()]);
        if !g.b("public") {
            left.extend([t("  "), pill("Secret", GREY)]);
        }
        let right = vec![grey(format!("{} {n} files   {} {}", icon::GIST, icon::COMMENT, g.n("comments")))];
        d.row(format!("/gist/{}", g.s("id")), left, right);
        d.sub(vec![grey(format!("Last active {}  {}", ago(g.s("updated_at")), first.s("language")))]);
        if !g.s("description").is_empty() {
            d.sub(vec![t(g.s("description"))]);
        }
        if me && !starred {
            d.act_here('X', "delete", Do::Call(call("DELETE", format!("gists/{}", g.s("id")), Value::Null, "deleted").ask("Delete this gist?")));
        }
    }
    none(&mut d, "There are no gists here.");
    d.next = next;
    Ok(d)
}

pub fn gist(a: &Ask, id: &str) -> Res<Doc> {
    let api = format!("gists/{id}");
    together!(
        g = a.c.get(&api),
        notes = maybe(a.c.list_as(&format!("{api}/comments?per_page=100"), FULL).map(|x| x.0)),
        star = Ok(a.c.is(&format!("{api}/star")))
    );
    let (g, star) = (g?, star?);
    let mut d = Doc::new(format!("{} · Gist", g.s("owner.login")));
    let own = g.s("owner.login") == &*a.c.me;
    d.item(Item { go: Some(format!("/{}", g.s("owner.login"))), ..Item::default() });
    d.put(Block::Side {
        src: face(g.at("owner")),
        cols: 4,
        rows: 2,
        body: vec![
            Block::Row {
                left: vec![b(g.s("owner.login")), t("  "), pill(if g.b("public") { "Public" } else { "Secret" }, GREY)],
                right: vec![
                    button(format!("{} {}", icon::STAR, if star { "Starred" } else { "Star" }), "act:s"),
                    t(" "),
                    button(format!("{} Fork", icon::FORK), "act:F"),
                ],
                indent: 0,
            },
            Block::Row { left: vec![grey(format!("Last active {}  ", ago(g.s("updated_at")))), t(g.s("description"))], right: vec![], indent: 0 },
        ],
    });
    if star {
        d.act('s', "Unstar", Do::Call(call("DELETE", format!("{api}/star"), Value::Null, "unstarred")));
    } else {
        d.act('s', "star", Do::Call(call("PUT", format!("{api}/star"), Value::Null, "starred")));
    }
    d.act('F', "fork", Do::Call(call("POST", format!("{api}/forks"), Value::Null, "forked").then(Then::GoTo("html_url"))));
    d.act('C', "clone", Do::Clone { url: g.s("git_pull_url").into(), name: id.into() });
    d.act('c', "comment", form("Comment", vec![field("/body", "Text", Kind::Long).must()], call("POST", format!("{api}/comments"), json!({}), "sent")));
    if own {
        d.act(
            'D',
            "description",
            form("Description", vec![field("/description", "Words", Kind::Line).is(g.s("description"))], call("PATCH", api.clone(), json!({}), "changed")),
        );
        d.act(
            'n',
            "add a file",
            form(
                "Add a file",
                vec![field("{file}", "File name", Kind::Line).must(), field("{content}", "Content", Kind::Long).must()],
                call("GISTFILE", api.clone(), json!({}), "added"),
            ),
        );
        d.act('X', "delete", Do::Call(call("DELETE", api.clone(), Value::Null, "deleted").ask("Delete this gist?").then(Then::Go("/gists".into()))));
    }
    for (name, f) in g.at("files").as_object().into_iter().flatten() {
        d.gap();
        d.item(Item { mark: true, ..Item::default() });
        d.put(Block::Open { head: true, color: FAINT });
        d.put(Block::Row {
            left: vec![ic(icon::CODE, GREY), b(name.clone())],
            right: vec![grey(format!("{}  {}", f.s("language"), bytes(f.n("size"))))],
            indent: 0,
        });
        d.act_here('Y', "Copy", Do::Copy(f.s("content").into()));
        if own {
            d.act_here(
                'E',
                "edit",
                Do::Form(Form {
                    title: format!("Edit {name}"),
                    fields: vec![
                        field("{file}", "File name", Kind::Line).is(name.clone()).must(),
                        field("{content}", "Content", Kind::Long).is(f.s("content")).must(),
                    ],
                    call: call("GISTFILE", api.clone(), json!({ "old": name }), "changed"),
                    edit: Some(1),
                    goes: false,
                }),
            );
            d.act_here(
                'x',
                "delete the file",
                Do::Call(call("PATCH", api.clone(), json!({ "files": { name.as_str(): null } }), "deleted").ask(format!("Delete {name}?"))),
            );
        }
        d.free(Block::Split);
        if name.to_lowercase().ends_with(".md") {
            markdown(&mut d, f.s("content"), &Base::default(), None);
        } else {
            for (i, l) in code::highlight(&code::of_file(name), f.s("content").trim_end_matches('\n')).into_iter().enumerate() {
                d.free(Block::Raw { gutter: vec![c(format!("{:>4}  ", i + 1), FAINT)], spans: l, bg: None, indent: 0 });
            }
        }
        d.free(Block::Close);
    }
    let notes = notes.unwrap_or_default();
    if notes.as_array().is_some_and(|n| !n.is_empty()) {
        d.gap();
        d.line(vec![b("Comments")], vec![]);
        for n in notes.as_array().into_iter().flatten() {
            talk::comment(&mut d, n, "", &format!("{api}/comments/{}", n.n("id")), a, own);
        }
    }
    Ok(d)
}
