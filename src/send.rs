//! Changes: a form's values put into its request, and the few that take more
//! than one step.

use crate::doc::{Call, Form, Kind};
use crate::gh::{Client, Fail, Json as _, Res, enc, enc_path};
use base64::Engine as _;
use serde_json::{Map, Value, json};
use std::io::Write as _;

fn set(body: &mut Value, at: &str, v: Value) {
    let mut here = body;
    for p in at.trim_start_matches('/').split('/') {
        if !here.is_object() {
            *here = Value::Object(Map::new());
        }
        here = &mut here[p];
    }
    *here = v;
}

/// The request of a filled-in form, or what is missing.
pub fn fill(f: &Form) -> Result<Call, String> {
    let mut call = f.call.clone();
    for x in &f.fields {
        let v = if matches!(x.kind, Kind::Long) { x.value.as_str() } else { x.value.trim() };
        if x.must && v.trim().is_empty() {
            return Err(format!("{} is needed", x.label.split(" (").next().unwrap_or("this")));
        }
        if x.at.starts_with('{') && call.path.contains(&x.at) {
            let path = matches!(call.method, "PAGE") || x.at == "{path}";
            call.path = call.path.replace(&x.at, &if path { enc_path(v) } else { enc(v) });
            continue;
        }
        let many = matches!(x.kind, Kind::Many(_) | Kind::From { many: true, .. });
        if v.is_empty() && (!x.clear || matches!(x.kind, Kind::Pick(_))) {
            continue;
        }
        let value = match &x.kind {
            _ if x.b64 => json!(base64::engine::general_purpose::STANDARD.encode(v)),
            _ if many => json!(v.lines().filter(|l| !l.is_empty()).collect::<Vec<_>>()),
            Kind::Bool => json!(v == "true"),
            Kind::Num => json!(v.parse::<i64>().map_err(|_| format!("{}: not a number", x.label))?),
            Kind::From { value: "number", .. } => v.parse::<i64>().map_or(Value::Null, |n| json!(n)),
            Kind::Pick(_) if matches!(v, "true" | "false") && x.at != "/make_latest" => json!(v == "true"),
            _ => json!(v),
        };
        set(&mut call.body, &x.at, value);
    }
    Ok(call)
}

/// The address a search form leads to.
pub fn address(f: &Form) -> String {
    let q: Vec<String> = f.fields.iter().filter(|x| !x.value.trim().is_empty()).map(|x| format!("{}={}", x.at, enc(x.value.trim()))).collect();
    let path = &f.call.path;
    if q.is_empty() { path.clone() } else { format!("{path}?{}", q.join("&")) }
}

fn take(body: &mut Value, name: &str) -> String {
    match body.as_object_mut().and_then(|o| o.remove(name)) {
        Some(Value::String(s)) => s,
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// `owner/repo#12`, or the address of an issue or a pull request.
fn number(s: &str) -> Option<(String, i64)> {
    let s = s.trim().trim_start_matches("https://github.com/");
    if let Some((repo, n)) = s.split_once('#').filter(|(r, _)| r.matches('/').count() == 1) {
        return Some((repo.into(), n.parse().ok()?));
    }
    let p: Vec<&str> = s.split(['/', '#', '?']).collect();
    match p[..] {
        [o, r, "issues" | "pull", n, ..] => Some((format!("{o}/{r}"), n.parse().ok()?)),
        _ => None,
    }
}

pub fn send(c: &Client, call: &Call) -> Res<Value> {
    let answer = one(c, call)?;
    for m in &call.more {
        one(c, m)?;
    }
    Ok(answer)
}

fn one(c: &Client, call: &Call) -> Res<Value> {
    let mut b = call.body.clone();
    let bad = |m: &str| Fail::Http(422, m.to_string());
    match call.method {
        "BRANCH" => {
            let from = take(&mut b, "{from}");
            let name = b.s("variables.i.name").to_string();
            let sha = c.get(&format!("{}/commits/{}", call.path, enc(&from)))?.s("sha").to_string();
            c.send("POST", &format!("{}/git/refs", call.path), &json!({ "ref": format!("refs/heads/{name}"), "sha": sha }))
        }
        "TRANSFER" => {
            let to = take(&mut b, "{repo}");
            let repo = c.get(&format!("repos/{to}"))?;
            let i = json!({ "issueId": call.path, "repositoryId": repo.s("node_id") });
            c.send("POST", "graphql", &json!({ "query": "mutation($i:TransferIssueInput!){transferIssue(input:$i){issue{url}}}", "variables": { "i": i } }))
        }
        "SUBISSUE" => {
            let n = take(&mut b, "{number}");
            let repo = call.path.split("/issues/").next().unwrap_or("");
            let id = c.get(&format!("{repo}/issues/{n}"))?.n("id");
            c.send("POST", &format!("{}/sub_issues", call.path), &json!({ "sub_issue_id": id }))
        }
        "PROJECTADD" => {
            let (repo, n) = number(&take(&mut b, "{address}")).ok_or_else(|| bad("not an issue's address"))?;
            let id = c.get(&format!("repos/{repo}/issues/{n}"))?;
            // (a pull request has another identity than its issue)
            let id = if id.at("pull_request").is_null() { id } else { c.get(&format!("repos/{repo}/pulls/{n}"))? };
            let i = json!({ "projectId": call.path, "contentId": id.s("node_id") });
            c.send(
                "POST",
                "graphql",
                &json!({ "query": "mutation($i:AddProjectV2ItemByIdInput!){addProjectV2ItemById(input:$i){item{id}}}", "variables": { "i": i } }),
            )
        }
        "GISTNEW" | "GISTFILE" => {
            let (file, content, old) = (take(&mut b, "{file}"), take(&mut b, "{content}"), take(&mut b, "old"));
            let key = if old.is_empty() { file.clone() } else { old };
            b["files"] = json!({ key: { "filename": file, "content": content } });
            c.send(if call.method == "GISTNEW" { "POST" } else { "PATCH" }, &call.path, &b)
        }
        "TOPICS" => {
            let words: Vec<String> = take(&mut b, "{topics}").split([' ', ',']).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
            c.send("PUT", &call.path, &json!({ "names": words }))
        }
        "EMAIL" => c.send("POST", &call.path, &json!({ "emails": [take(&mut b, "{email}")] })),
        "RULESET" => {
            let branch = take(&mut b, "{branch}");
            let approvals = b["{approvals}"].as_i64().unwrap_or(0);
            let rules: Vec<Value> = b
                .a("{rules}")
                .iter()
                .map(|r| match r.as_str() {
                    Some("pull_request") => json!({ "type": "pull_request", "parameters": { "required_approving_review_count": approvals, "dismiss_stale_reviews_on_push": false, "require_code_owner_review": false, "require_last_push_approval": false, "required_review_thread_resolution": false } }),
                    x => json!({ "type": x }),
                })
                .collect();
            for k in ["{rules}", "{approvals}"] {
                b.as_object_mut().map(|o| o.remove(k));
            }
            b["rules"] = json!(rules);
            b["conditions"] = json!({ "ref_name": { "include": [branch], "exclude": [] } });
            c.send("POST", &call.path, &b)
        }
        // only `gh` can seal a secret here; the value goes through a pipe, not its arguments
        "SECRET" => {
            let (name, value) = (take(&mut b, "{name}"), take(&mut b, "{value}"));
            if name.starts_with('-') {
                return Err(bad("not a name for a secret"));
            }
            let run = || -> std::io::Result<std::process::Output> {
                let pipe = std::process::Stdio::piped;
                let mut p =
                    std::process::Command::new("gh").args(["secret", "set", &name, "-R", &call.path]).stdin(pipe()).stdout(pipe()).stderr(pipe()).spawn()?;
                p.stdin.take().map_or(Ok(()), |mut i| i.write_all(value.as_bytes()))?;
                p.wait_with_output()
            };
            let out = run().map_err(|e| bad(&format!("gh: {e}")))?;
            if out.status.success() { Ok(Value::Null) } else { Err(bad(String::from_utf8_lossy(&out.stderr).trim())) }
        }
        m => {
            if let Some(o) = b.as_object_mut() {
                if let Some(due) = o.remove("{due}") {
                    let due = due.as_str().unwrap_or("").to_string();
                    if !due.is_empty() || m == "PATCH" {
                        o.insert("due_on".into(), if due.is_empty() { Value::Null } else { json!(format!("{due}T12:00:00Z")) });
                    }
                }
                if let Some(i) = o.remove("{inputs}") {
                    let all: Map<String, Value> =
                        i.as_str().unwrap_or("").lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_string(), json!(v.trim()))).collect();
                    o.insert("inputs".into(), Value::Object(all));
                }
            }
            c.send(m, &call.path, &b)
        }
    }
}

/// Put a file of this computer into a repository or onto a release.
pub fn upload(c: &Client, path: &str, repo_file: bool, branch: &str, name: &str, message: &str, bytes: &[u8]) -> Res<Value> {
    if !repo_file {
        let at = format!("{path}?name={}", enc(name));
        return c.send_bytes("POST", &at, "application/octet-stream", Some(bytes));
    }
    let at = format!("{}{}", path, enc_path(name));
    let mut body = json!({ "message": message, "content": base64::engine::general_purpose::STANDARD.encode(bytes), "branch": branch });
    match c.get(&format!("{at}?ref={}", enc(branch))) {
        Ok(old) => body["sha"] = json!(old.s("sha")),
        Err(Fail::Http(404, _)) => {}
        Err(e) => return Err(e),
    }
    c.send("PUT", &at, &body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{call, field, pick};

    #[test]
    fn a_form_becomes_its_request() {
        let mut f = Form {
            title: String::new(),
            fields: vec![
                field("/a/b", "Deep", Kind::Line).is(" x "),
                field("/on", "On", Kind::Bool).is("false"),
                field("/l", "Many", Kind::Many(vec![])).is("p\nq"),
                field("/skip", "Skip", Kind::Line),
                field("/clear", "Clear", Kind::Line).is(""),
                field("{path}", "Path", Kind::Line).is("d/a b"),
                field("/c", "C", Kind::Long).b64().is("hi\n"),
                field("/p", "P", pick(&[("", "none")])).is(""),
            ],
            call: call("PUT", "x/{path}", json!({ "keep": 1 }), ""),
            edit: None,
            goes: false,
        };
        let c = fill(&f).unwrap();
        assert_eq!(c.path, "x/d/a%20b");
        assert_eq!(c.body, json!({"keep":1,"a":{"b":"x"},"on":false,"l":["p","q"],"clear":"","c":"aGkK"}));
        f.fields[3].must = true;
        assert_eq!(fill(&f).unwrap_err(), "Skip is needed");
    }

    #[test]
    fn issue_addresses() {
        assert_eq!(number("https://github.com/o/r/pull/12/files"), Some(("o/r".into(), 12)));
        assert_eq!(number("o/r#3"), Some(("o/r".into(), 3)));
        assert_eq!(number("o/r"), None);
    }
}
