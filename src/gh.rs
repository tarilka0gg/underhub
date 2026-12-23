//! GitHub's API: REST and GraphQL with the user's token, and pages kept on
//! disk so that one seen before shows at once and an unchanged one is free.

use serde_json::{Value, json};
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, SystemTime};

/// Reading a JSON value by a dotted path.
pub trait Json {
    fn at(&self, path: &str) -> &Value;
    fn s(&self, path: &str) -> &str {
        self.at(path).as_str().unwrap_or("")
    }
    fn n(&self, path: &str) -> i64 {
        self.at(path).as_i64().unwrap_or(0)
    }
    fn b(&self, path: &str) -> bool {
        self.at(path).as_bool().unwrap_or(false)
    }
    fn a(&self, path: &str) -> &[Value] {
        self.at(path).as_array().map_or(&[], Vec::as_slice)
    }
}

impl Json for Value {
    fn at(&self, path: &str) -> &Value {
        path.split('.').filter(|p| !p.is_empty()).fold(self, |v, p| p.parse::<usize>().map_or_else(|_| &v[p], |i| if v.is_array() { &v[i] } else { &v[p] }))
    }
}

#[derive(Clone, Debug)]
pub enum Fail {
    /// Asked of the disk only, and it is not there.
    Miss,
    /// GitHub said no: the status and its words.
    Http(u16, String),
    Net(String),
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Fail::Miss => write!(f, "not loaded yet"),
            Fail::Http(_, m) | Fail::Net(m) => write!(f, "{m}"),
        }
    }
}

pub type Res<T> = Result<T, Fail>;

/// One answer: the body, and the address of the next page.
struct Answer {
    body: Vec<u8>,
    next: Option<String>,
}

/// Answers for the crawler where the token may not look.
#[cfg(test)]
fn made_up(what: &str) -> Option<Value> {
    let one = json!({ "id": 1, "name": "n", "title": "t", "key": "ssh-ed25519 A", "key_id": "K", "number": 1, "html_url": "https://github.com/a/b", "package_type": "container",
        "owner": { "login": "octocat" }, "metadata": { "container": { "tags": ["latest"] } } });
    let is = |s: &str| what.starts_with(s);
    if is("user/keys") || is("user/gpg_keys") || is("user/ssh_signing_keys") || what.contains("/packages") {
        return Some(if what.contains("/packages/") && !what.contains("/versions") { one } else { json!([one]) });
    }
    let p = json!({ "number": 1, "title": "Plan", "url": "https://github.com/users/octocat/projects/1", "owner": { "login": "octocat" } });
    let full = json!({ "id": "P", "title": "Plan", "field": { "id": "F", "options": [{ "id": "o", "name": "Todo" }] }, "items": { "nodes": [
        { "id": "I", "fieldValueByName": { "optionId": "o" }, "content": { "__typename": "DraftIssue", "title": "x" } }] } });
    let some = json!({ "id": "U", "projectsV2": { "nodes": [p] }, "projectV2": full });
    what.contains("projectV2(")
        .then(|| json!({ "user": some, "organization": some, "repository": some }))
        .or_else(|| what.contains("projectsV2(").then(|| json!({ "user": some, "organization": some, "repository": some })))
}

#[derive(Clone)]
pub struct Client {
    agent: ureq::Agent,
    token: Arc<str>,
    api: Arc<str>,
    /// Where pages are kept; None keeps nothing.
    dir: Option<Arc<PathBuf>>,
    /// Answer from the disk only.
    pub cached: bool,
    /// And do without what is not there yet (`soon`).
    pub half: bool,
    pub me: Arc<str>,
    /// Tests: changes are written down here instead of being sent.
    #[cfg(test)]
    pub log: Option<Arc<std::sync::Mutex<Vec<Value>>>>,
}

/// When something was last changed from here (seconds).
static CHANGED: AtomicU64 = AtomicU64::new(0);
/// Counts the answers that came.
pub static ARRIVED: AtomicU64 = AtomicU64::new(0);
/// How many questions GitHub still takes this hour: REST, GraphQL.
static LEFT: [AtomicU64; 2] = [AtomicU64::new(u64::MAX), AtomicU64::new(u64::MAX)];

/// Is there enough left to ask for what may not be needed?
pub fn plenty() -> bool {
    LEFT.iter().all(|l| l.load(Relaxed) > 1500)
}

const LIMIT: u64 = 64 << 20;
const JSON: &str = "application/vnd.github+json";
const KEEP: Duration = Duration::from_secs(30 * 24 * 3600);

pub fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("underhub")
}

/// A folder only its owner may read: private repositories' pages are in it.
pub fn private_dir(dir: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)
}

/// The one `gh` keeps in its file (it may keep it in a keyring: then `gh` is
/// asked, which takes longer).
fn token_in_file() -> Option<String> {
    let dir = std::env::var_os("GH_CONFIG_DIR").map(PathBuf::from).or_else(|| {
        let up = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
        Some(up.join("gh"))
    })?;
    token_of(&std::fs::read_to_string(dir.join("hosts.yml")).ok()?)
}

/// `oauth_token` right under `github.com:`, not one of the other `users`.
fn token_of(yml: &str) -> Option<String> {
    let mut lines = yml.lines().skip_while(|l| l.trim_end() != "github.com:").skip(1).take_while(|l| l.is_empty() || l.starts_with(' ')).peekable();
    let deep = |l: &str| l.len() - l.trim_start().len();
    let first = deep(lines.peek()?);
    let t = lines.filter(|l| deep(l) == first).find_map(|l| l.trim().strip_prefix("oauth_token:"))?.trim().trim_matches(['"', '\'']);
    (!t.is_empty()).then(|| t.to_string())
}

/// The token: `GH_TOKEN`, `GITHUB_TOKEN`, or the one the `gh` command has.
pub fn find_token() -> Option<String> {
    for name in ["GH_TOKEN", "GITHUB_TOKEN"] {
        if let Some(t) = std::env::var(name).ok().filter(|t| !t.trim().is_empty()) {
            return Some(t.trim().to_string());
        }
    }
    if let Some(t) = token_in_file() {
        return Some(t);
    }
    let out = std::process::Command::new("gh").args(["auth", "token"]).stderr(std::process::Stdio::null()).output().ok()?;
    let t = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !t.is_empty()).then_some(t)
}

fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

/// `s` as a part of an address.
pub fn enc(s: &str) -> String {
    s.bytes().fold(String::new(), |mut o, b| {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            o.push(b as char)
        } else {
            o.push_str(&format!("%{b:02X}"))
        }
        o
    })
}

/// `s` as a path: its slashes stay.
pub fn enc_path(s: &str) -> String {
    s.split('/').map(enc).collect::<Vec<_>>().join("/")
}

pub fn dec(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(x) => {
                out.push(x);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// GitHub's own words for a failure.
fn words(status: u16, body: &[u8]) -> String {
    let v: Value = serde_json::from_slice(body).unwrap_or_default();
    let mut m = v.s("message").to_string();
    for e in v.a("errors") {
        let more = if e.is_string() {
            e.as_str().unwrap_or("").to_string()
        } else if e.s("message").is_empty() {
            format!("{} {}", e.s("field"), e.s("code").replace('_', " "))
        } else {
            e.s("message").to_string()
        };
        if !more.trim().is_empty() && !m.contains(&more) {
            m = format!("{m}: {more}");
        }
    }
    match status {
        401 => "GitHub does not take the token: run `gh auth login`".into(),
        _ if m.is_empty() => format!("GitHub answered {status}"),
        404 => "not found (or not for this account)".into(),
        _ => crate::text::clean_str(&m).unwrap_or(m).replace('\n', " "),
    }
}

impl Client {
    pub fn new(token: &str, api: &str, keep: bool) -> Client {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .allow_non_standard_methods(true)
            .https_only(api.starts_with("https://"))
            .user_agent("underhub")
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(120)))
            // (a page asks for a dozen things at once; a new connection costs three times a request)
            .max_idle_connections(32)
            .max_idle_connections_per_host(24)
            .max_idle_age(Duration::from_secs(50))
            // (128 KB each by default, twice for every connection; TLS sends 16 at a time)
            .input_buffer_size(16 << 10)
            .output_buffer_size(16 << 10)
            .build()
            .new_agent();
        // (a folder for each token: another account sees other pages)
        let dir = keep.then(|| cache_dir().join("api").join(format!("{:016x}", hash(token)))).filter(|d| private_dir(d).is_ok());
        Client {
            agent,
            token: token.into(),
            api: api.trim_end_matches('/').into(),
            dir: dir.map(Arc::new),
            cached: false,
            half: false,
            me: "".into(),
            #[cfg(test)]
            log: None,
        }
    }

    pub fn kept_only(&self) -> Client {
        Client { cached: true, ..self.clone() }
    }

    /// For a page shown before all of it has come.
    pub fn half(&self) -> Client {
        Client { half: true, ..self.kept_only() }
    }

    /// What a page can be shown without for a moment.
    pub fn soon<T: Default>(&self, r: Res<T>) -> Res<T> {
        match r {
            Err(Fail::Miss) if self.half => Ok(T::default()),
            r => r,
        }
    }

    fn url(&self, path: &str) -> String {
        if path.starts_with("http") { path.to_string() } else { format!("{}/{}", self.api, path.trim_start_matches('/')) }
    }

    /// Is this address GitHub's API? Only it gets the token.
    fn ours(&self, url: &str) -> bool {
        url.strip_prefix(&*self.api).is_some_and(|r| r.starts_with('/')) || (self.api.starts_with("https://") && url.starts_with("https://uploads.github.com/"))
    }

    fn run(&self, method: &str, url: &str, accept: &str, etag: Option<&str>, kind: &str, body: Option<&[u8]>) -> Res<(u16, Vec<u8>, String, Option<String>)> {
        let mut req = ureq::http::Request::builder().method(method).uri(url).header("accept", accept);
        if self.ours(url) {
            req = req.header("authorization", format!("Bearer {}", self.token)).header("x-github-api-version", "2022-11-28");
        }
        if let Some(e) = etag {
            req = req.header("if-none-match", e);
        }
        let bad = |e: &dyn std::fmt::Display| Fail::Net(format!("no answer from GitHub: {e}"));
        let mut res = match body {
            Some(b) => self.agent.run(req.header("content-type", kind).body(b).map_err(|e| bad(&e))?),
            None => self.agent.run(req.body(()).map_err(|e| bad(&e))?),
        }
        .map_err(|e| bad(&e))?;
        let head = |n: &str| res.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
        let (status, tag, link, left, reset) =
            (res.status().as_u16(), head("etag").unwrap_or_default(), head("link"), head("x-ratelimit-remaining"), head("x-ratelimit-reset"));
        let which = ["core", "graphql"].iter().position(|r| head("x-ratelimit-resource").as_deref() == Some(r));
        if let (Some(i), Some(n)) = (which, left.as_deref().and_then(|l| l.parse().ok())) {
            LEFT[i].store(n, Relaxed);
        }
        let next = link.and_then(|l| l.split(',').find(|p| p.contains("rel=\"next\"")).and_then(|p| Some(p.split('<').nth(1)?.split('>').next()?.to_string())));
        let mut out = Vec::new();
        res.body_mut().as_reader().take(LIMIT).read_to_end(&mut out).map_err(|e| bad(&e))?;
        if matches!(status, 403 | 429) && left.as_deref() == Some("0") {
            let at = reset.and_then(|r| r.parse::<u64>().ok()).unwrap_or(0);
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            return Err(Fail::Http(429, format!("GitHub's limit is used up; again in {} s", at.saturating_sub(now))));
        }
        Ok((status, out, tag, next))
    }

    fn file(&self, key: &str) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(format!("{:016x}", hash(key))))
    }

    /// What the disk has for `key`: its tag and the answer.
    fn kept(&self, key: &str) -> Option<(String, Answer)> {
        let all = std::fs::read(self.file(key)?).ok()?;
        let end = all.iter().position(|&b| b == b'\n')?;
        let head: Value = serde_json::from_slice(&all[..end]).ok()?;
        (head.s("key") == key)
            .then(|| (head.s("tag").to_string(), Answer { body: all[end + 1..].to_vec(), next: head.at("next").as_str().map(str::to_string) }))
    }

    fn keep(&self, key: &str, tag: &str, a: &Answer) {
        let Some(path) = self.file(key).filter(|_| a.body.len() < 8 << 20) else { return };
        let mut all = json!({ "key": key, "tag": tag, "next": a.next }).to_string().into_bytes();
        all.push(b'\n');
        all.extend_from_slice(&a.body);
        // written aside and renamed: two loads of a page do not mix
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let part = path.with_extension(format!("{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        if std::fs::write(&part, all).is_err() || std::fs::rename(&part, &path).is_err() {
            let _ = std::fs::remove_file(&part);
        }
        ARRIVED.fetch_add(1, Relaxed);
    }

    fn read(&self, path: &str, accept: &str) -> Res<Answer> {
        let url = self.url(path);
        let key = format!("{accept} {url}");
        let old = self.kept(&key);
        if self.cached {
            return old.map(|o| o.1).ok_or(Fail::Miss);
        }
        let tag = old.as_ref().map(|o| o.0.as_str()).filter(|t| !t.is_empty());
        let (status, body, new_tag, next) = self.run("GET", &url, accept, tag, "", None)?;
        match (status, old) {
            (304, Some((_, a))) => {
                // (looked at now)
                if let Some(f) = self.file(&key).and_then(|p| std::fs::File::options().write(true).open(p).ok()) {
                    let _ = f.set_modified(SystemTime::now());
                }
                Ok(a)
            }
            (200..=299, _) => {
                let a = Answer { body, next };
                self.keep(&key, &new_tag, &a);
                Ok(a)
            }
            #[cfg(test)]
            (403 | 404, _) if self.log.is_some() && made_up(path).is_some() => {
                Ok(Answer { body: made_up(path).unwrap_or_default().to_string().into_bytes(), next: None })
            }
            _ => Err(Fail::Http(status, words(status, &body))),
        }
    }

    fn json(body: &[u8]) -> Res<Value> {
        if body.is_empty() {
            return Ok(Value::Null);
        }
        let mut v = serde_json::from_slice(body).map_err(|e| Fail::Net(format!("GitHub's answer makes no sense: {e}")))?;
        crate::text::clean(&mut v);
        Ok(v)
    }

    pub fn get(&self, path: &str) -> Res<Value> {
        Self::json(&self.read(path, JSON)?.body)
    }

    /// `get` for what several pages need (a repository's counts and rights):
    /// not asked again within two minutes, unless something was changed.
    pub fn soft(&self, path: &str) -> Res<Value> {
        let key = format!("{JSON} {}", self.url(path));
        match self.kept(&key).filter(|_| self.fresh(&key)) {
            Some((_, a)) => Self::json(&a.body),
            None => self.get(path),
        }
    }

    fn fresh(&self, key: &str) -> bool {
        self.file(key).and_then(|f| f.metadata().ok()?.modified().ok()).is_some_and(|t| {
            t.elapsed().is_ok_and(|a| a < Duration::from_secs(120))
                && t.duration_since(SystemTime::UNIX_EPOCH).is_ok_and(|d| d.as_secs() > CHANGED.load(Relaxed))
        })
    }

    /// `soft` for a GraphQL question.
    pub fn soft_graphql(&self, query: &str, vars: Value) -> Res<Value> {
        let key = format!("graphql {}", json!({ "query": query, "variables": vars }));
        match self.kept(&key).filter(|_| self.fresh(&key)) {
            Some((_, a)) => Self::json(&a.body),
            None => self.graphql(query, vars),
        }
    }

    /// A list, and the address of its next page.
    pub fn list(&self, path: &str) -> Res<(Value, Option<String>)> {
        let a = self.read(path, JSON)?;
        Ok((Self::json(&a.body)?, a.next))
    }

    /// `list` with another media type (text matches, stars with their dates).
    pub fn list_as(&self, path: &str, accept: &str) -> Res<(Value, Option<String>)> {
        let a = self.read(path, accept)?;
        Ok((Self::json(&a.body)?, a.next))
    }

    pub fn raw(&self, path: &str, accept: &str) -> Res<Vec<u8>> {
        Ok(self.read(path, accept)?.body)
    }

    /// Does this address answer yes (204)? Starred, following and the like.
    pub fn is(&self, path: &str) -> bool {
        self.read(path, JSON).is_ok()
    }

    /// What does not change any more: asked for only if it is not kept.
    pub fn graphql_once(&self, query: &str, vars: Value) -> Res<Value> {
        let body = json!({ "query": query, "variables": vars });
        match self.kept(&format!("graphql {body}")) {
            Some(k) => Self::json(&k.1.body),
            None => self.graphql(query, vars),
        }
    }

    pub fn graphql(&self, query: &str, vars: Value) -> Res<Value> {
        let body = json!({ "query": query, "variables": vars });
        let key = format!("graphql {body}");
        if self.cached {
            return Self::json(&self.kept(&key).ok_or(Fail::Miss)?.1.body);
        }
        let v = self.send("POST", "graphql", &body);
        #[cfg(test)]
        let v = v.or_else(|e| if self.log.is_some() && e.to_string().contains("lacks") { made_up(query).ok_or(e) } else { Err(e) });
        let v = v?;
        self.keep(&key, "", &Answer { body: v.to_string().into_bytes(), next: None });
        Ok(v)
    }

    /// A change. GraphQL's answer comes without its `data` wrapping.
    pub fn send(&self, method: &str, path: &str, body: &Value) -> Res<Value> {
        let bytes = if body.is_null() { None } else { Some(body.to_string().into_bytes()) };
        // (PUT without a body must say that it is empty)
        let bytes = bytes.or_else(|| (method != "DELETE").then(Vec::new));
        self.send_bytes(method, path, "application/json", bytes.as_deref())
    }

    pub fn send_bytes(&self, method: &str, path: &str, kind: &str, bytes: Option<&[u8]>) -> Res<Value> {
        #[cfg(test)]
        if let Some(log) = &self.log {
            let body: Value = bytes.and_then(|b| serde_json::from_slice(b).ok()).unwrap_or_default();
            log.lock().unwrap().push(json!({ "method": method, "path": path, "body": body }));
            if path != "graphql" || !body.s("query").starts_with(['q', '{']) {
                return Ok(json!({}));
            }
        } else {
            assert!(!self.api.contains("github.com"), "a test would change something on GitHub");
        }
        let (status, body, _, _) = self.run(method, &self.url(path), JSON, None, kind, bytes)?;
        if !(200..=299).contains(&status) {
            return Err(Fail::Http(status, words(status, &body)));
        }
        let v = Self::json(&body)?;
        // (GraphQL's questions come this way too)
        if path != "graphql" || bytes.is_some_and(|b| b.windows(8).take(30).any(|w| w == b"mutation")) {
            CHANGED.store(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs()), Relaxed);
        }
        if path != "graphql" {
            return Ok(v);
        }
        if let Some(e) = v.a("errors").first() {
            let m = if e.s("type") == "INSUFFICIENT_SCOPES" { scopes(e.s("message")) } else { e.s("message").to_string() };
            // (part of a page may still be there)
            if v.at("data").is_null() || !path.is_empty() && v["data"].as_object().is_some_and(|o| o.values().all(Value::is_null)) {
                return Err(Fail::Http(if e.s("type") == "NOT_FOUND" { 404 } else { 403 }, m));
            }
        }
        Ok(v["data"].clone())
    }

    /// Save what an address gives as a file; returns its size.
    pub fn download(&self, path: &str, accept: &str, to: &std::path::Path) -> Res<u64> {
        let bad = |e: &dyn std::fmt::Display| Fail::Net(format!("download failed: {e}"));
        let url = self.url(path);
        let mut req = self.agent.get(&url).config().timeout_global(None).timeout_recv_response(Some(Duration::from_secs(60))).build().header("accept", accept);
        if self.ours(&url) {
            req = req.header("authorization", format!("Bearer {}", self.token));
        }
        let mut res = req.call().map_err(|e| bad(&e))?;
        let status = res.status().as_u16();
        if !(200..=299).contains(&status) {
            let body = res.body_mut().read_to_vec().unwrap_or_default();
            return Err(Fail::Http(status, words(status, &body)));
        }
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(to).map_err(|e| bad(&e))?;
        std::io::copy(&mut res.body_mut().as_reader(), &mut file).map_err(|e| {
            let _ = std::fs::remove_file(to);
            bad(&e)
        })
    }

    /// Any file on the web, without the token.
    pub fn plain(&self, url: &str) -> Res<Vec<u8>> {
        let (status, body, _, _) = self.run("GET", url, "*/*", None, "", None)?;
        if (200..=299).contains(&status) { Ok(body) } else { Err(Fail::Http(status, format!("answered {status}"))) }
    }

    /// Forget pages not looked at for a month.
    pub fn tidy(&self) {
        let Some(dir) = &self.dir else { return };
        for e in std::fs::read_dir(&**dir).into_iter().flatten().flatten() {
            let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|a| a > KEEP));
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// Which right the token lacks, and how to give it.
fn scopes(m: &str) -> String {
    let need = m.split("['").nth(1).and_then(|r| r.split('\'').next()).unwrap_or("read:project");
    format!("the token lacks `{need}`: run `gh auth refresh -s {}`", need.replace("read:project", "project"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_goes_to_github_only() {
        let c = Client::new("t", "https://api.github.com", false);
        assert!(c.ours("https://api.github.com/user") && c.ours("https://uploads.github.com/x"));
        for u in ["https://api.github.com.evil.org/x", "https://camo.githubusercontent.com/x", "https://evil.org/?https://api.github.com/"] {
            assert!(!c.ours(u), "{u}");
        }
    }

    #[test]
    fn the_token_of_the_account_in_use_is_read() {
        let yml = "ghe.example.com:\n    oauth_token: no\ngithub.com:\n    users:\n        other:\n            oauth_token: other\n    git_protocol: https\n    oauth_token: yes\n    user: me\n";
        assert_eq!(token_of(yml).as_deref(), Some("yes"));
        assert_eq!(token_of("github.com:\n    users:\n        a:\n            oauth_token: x\n    user: a\n"), None);
        assert_eq!(token_of(""), None);
    }

    #[test]
    fn addresses_and_paths() {
        assert_eq!(enc("a b/ї#"), "a%20b%2F%D1%97%23");
        assert_eq!(enc_path("src/a b.rs"), "src/a%20b.rs");
        assert_eq!(dec("a%20b%2f%D1%97%"), "a b/ї%");
        let v = json!({"a":{"b":[{"c":"x"}]}});
        assert_eq!(v.s("a.b.0.c"), "x");
        assert_eq!(v.s("a.z.0.c"), "");
    }

    #[test]
    fn failures_in_github_words() {
        assert_eq!(
            words(422, br#"{"message":"Validation Failed","errors":[{"field":"name","code":"already_exists"}]}"#),
            "Validation Failed: name already exists"
        );
        assert!(scopes("... one of the following scopes: ['read:project'], but").contains("-s project"));
    }
}
