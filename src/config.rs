//! What is remembered between runs: the picture style, the folder clones go
//! to, and the pages opened most lately.

use crate::gh::{Json as _, private_dir};
use serde_json::{Value, json};
use std::path::PathBuf;
use underlay::Style;

pub struct Config {
    pub style: Style,
    pub folder: String,
    /// GitHub's colours, not the terminal's.
    pub github: bool,
    /// GitHub's icons: a font has them; None until looked for.
    pub icons: Option<bool>,
    /// Repositories and people opened, the last one first.
    pub seen: Vec<String>,
    path: Option<PathBuf>,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

/// `~/x` as a full path.
pub fn expand(p: &str) -> PathBuf {
    match p.strip_prefix('~') {
        Some(r) if r.is_empty() || r.starts_with('/') => home().join(r.trim_start_matches('/')),
        _ => PathBuf::from(p),
    }
}

impl Config {
    pub fn load() -> Config {
        let dir = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home().join(".config"), PathBuf::from).join("underhub");
        let path = dir.join("config.json");
        let v: Value = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Config {
            style: Style::from_name(v.s("style")).unwrap_or(Style::Image),
            folder: if v.s("folder").is_empty() { "~/projects".into() } else { v.s("folder").into() },
            github: v.s("colours") != "terminal",
            icons: v.at("icons").as_bool().or_else(|| Some(crate::icon::here())),
            seen: v.a("seen").iter().filter_map(Value::as_str).map(str::to_string).collect(),
            path: Some(path),
        }
    }

    #[cfg(test)]
    pub fn none() -> Config {
        Config { style: Style::Image, folder: "~/projects".into(), github: true, icons: None, seen: vec![], path: None }
    }

    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        let _ = path.parent().map(private_dir);
        let v = json!({ "style": self.style.name(), "folder": self.folder, "colours": if self.github { "github" } else { "terminal" }, "icons": self.icons, "seen": self.seen });
        let part = path.with_extension("new");
        if std::fs::write(&part, format!("{v:#}\n")).is_ok() {
            let _ = std::fs::rename(&part, path);
        }
    }

    pub fn saw(&mut self, what: &str) {
        self.seen.retain(|s| s != what);
        self.seen.insert(0, what.to_string());
        self.seen.truncate(60);
    }
}
