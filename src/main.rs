//! underhub: GitHub in the terminal.

mod app;
mod chart;
mod code;
mod config;
#[cfg(test)]
mod crawl;
mod doc;
mod gh;
mod icon;
mod input;
mod md;
mod over;
mod pages;
mod pics;
mod probe;
mod send;
mod svg;
mod text;
mod tiles;
mod wake;

use std::io::{IsTerminal as _, Write as _};

const HELP: &str = "hub - GitHub in the terminal

  hub                     home
  hub owner/repo          a repository; also owner/repo#12, @name
  hub ADDRESS             any github.com page
  hub WORDS               search
  hub --print PAGE        a page as plain text, for pipes (first page of a list)
  hub --version

It signs in with GH_TOKEN, or with the token of the `gh` command
(`gh auth login`). In the window: ? shows the keys, . what can be done.
";

/// A page's threads and pictures come and go: what they leave is given back to
/// the system, not kept for each thread (half the memory).
fn thrifty() {
    #[cfg(target_env = "gnu")]
    // SAFETY: plain settings, made before any other thread is there
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
        libc::mallopt(libc::M_MMAP_THRESHOLD, 128 << 10);
        libc::mallopt(libc::M_TRIM_THRESHOLD, 128 << 10);
    }
}

fn main() {
    thrifty();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => return print!("{HELP}"),
        Some("-V" | "--version") => return println!("underhub {}", env!("CARGO_PKG_VERSION")),
        Some(a) if a.starts_with("--") && a != "--print" => {
            eprintln!("hub: unknown option {a}\n\n{HELP}");
            std::process::exit(2);
        }
        _ => {}
    }
    let Some(token) = gh::find_token() else {
        eprintln!("hub: not signed in. Run `gh auth login`, or set GH_TOKEN.");
        std::process::exit(1);
    };
    // (another address is for tests and GitHub Enterprise)
    let api = std::env::var("UNDERHUB_API").unwrap_or_else(|_| "https://api.github.com".into());
    let mut client = gh::Client::new(&token, &api, true);
    let me = client.kept_only().get("user").or_else(|_| client.get("user"));
    match me {
        Ok(u) => client.me = gh::Json::s(&u, "login").into(),
        Err(e) => {
            eprintln!("hub: {e}");
            std::process::exit(1);
        }
    }
    let print = args.first().is_some_and(|a| a == "--print");
    let words = args[usize::from(print)..].join(" ");
    let route = if words.is_empty() { "/".to_string() } else { over::address(&words, "") };
    let done = if print { print_page(&client, &route) } else { run(client, &route) };
    if let Err(e) = done {
        eprintln!("hub: {e}");
        std::process::exit(1);
    }
}

/// The page as text, without colours and pictures.
fn print_page(c: &gh::Client, route: &str) -> Result<(), String> {
    if let Ok(v) = c.soft("emojis") {
        md::learn_emoji(&v);
    }
    let d = pages::load(c, route, None).map_err(|e| e.to_string())?;
    let width = std::env::var("COLUMNS").ok().and_then(|c| c.parse().ok()).unwrap_or(120);
    let sp = doc::Space { width, height: 20, cell: (0, 0), shift: 0, fold: true, size: &|_| None };
    let mut out = std::io::stdout().lock();
    let text: String = [&d.side, &d.blocks]
        .iter()
        .flat_map(|b| doc::layout(b, &sp))
        .map(|l| icon::plain(l.spans.iter().map(|s| s.text.as_str()).collect::<String>().trim_end()) + "\n")
        .collect();
    // (a closed pipe is no failure)
    let _ = writeln!(out, "{}\n\n{text}", d.title);
    Ok(())
}

fn run(client: gh::Client, route: &str) -> Result<(), String> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err("no terminal here; `hub --print PAGE` writes a page as text".into());
    }
    underlay::kitty::remove_stale();
    let saved = underlay::term::saved_mode().map_err(|e| e.to_string())?;
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        // a page's thread that fails is told in the window
        if std::thread::current().name() == Some("main") {
            let _ = std::io::stdout().write_all(input::PASTE_OFF);
            underlay::term::restore(&saved);
            hook(i);
        }
    }));
    let screen = underlay::term::Screen::enter().map_err(|e| e.to_string())?;
    let graphics = probe::probe();
    wake::on_new_size();
    let _ = std::io::stdout().write_all(input::PASTE_ON);
    let mut app = app::App::new(client, graphics);
    app.open(route);
    app.run();
    let _ = std::io::stdout().write_all(input::PASTE_OFF);
    drop(screen);
    Ok(())
}
