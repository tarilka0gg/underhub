# underhub

GitHub in the terminal: the pages of github.com, with their pictures, in one window. Written in Rust; pictures are drawn by [underlay](https://github.com/tarilka0gg/underlay). The command is `hub`.

![A repository](assets/repository.png)

![A pull request's changes](assets/diff.png)

![Search](assets/search.png)

## What it does

- **Pages like the web's.** The same header, tabs, file table, sidebars and buttons, to click or to press. Home, inbox, your repositories, issues, pull requests, stars, explore, gists. Every page is a github.com address, so links in READMEs and comments open here, and `esc` goes back.
- **Tabs.** Several repositories, issues or any other pages at once: one is shown, the others load and wait in the background, each with its own way back.
- **Search everything.** Repositories, people, organizations, issues, pull requests, code, commits, discussions and topics, with GitHub's own filters.
- **Repositories.** README with pictures, badges, tables and playing GIFs and SVGs, coloured files, blame, history, branches, tags, compare, releases, wiki. Insights with charts: pulse, contributors, community, traffic, commits, code frequency, dependencies, network, forks, Actions metrics. Edit, create, upload and delete files.
- **Issues and pull requests.** Timelines, comments, reactions, labels, review with notes on lines, merge, checks.
- **Actions.** Runs, jobs, logs, run again, stop, start a workflow, artifacts.
- **Also** discussions, projects, gists, profiles, organizations, teams, repository settings, security alerts.
- **Light.** Pages seen before show at once from the disk and then refresh. An idle window uses no CPU.

[docs/GOALS.md](docs/GOALS.md) lists what works, what is untried, and what GitHub's API does not allow.

## Install

One file that runs on any 64-bit Linux (Intel, AMD or ARM):

```sh
curl -L https://github.com/tarilka0gg/underhub/releases/latest/download/hub-linux-$(uname -m).tar.gz | tar xz
install -Dm755 hub-linux-$(uname -m)/hub ~/.local/bin/hub
```

Or build it, with Rust 1.88 or newer:

```sh
./install.sh        # builds, then copies hub to ~/.local/bin
gh auth login       # once, if you are not signed in with gh
hub
```

`hub` signs in with `GH_TOKEN` or the token of the [`gh`](https://cli.github.com) command. Some pages need more rights than `gh` asks for at first; the page then says which command adds them, for example `gh auth refresh -s project`. Setting an Actions secret needs `gh` itself.

Pictures need a terminal with kitty graphics (underterm, Ghostty, kitty); others get text art.

## Use

```sh
hub                         # home
hub owner/repo              # also owner/repo#12, @name, or any github.com address
hub some words              # search
hub --print owner/repo      # a page as plain text
```

| Key | |
|---|---|
| `j` `k`, arrows, `space`, `g` `G` | move |
| `enter` / `esc` | open / back (`]` forward again) |
| `/` | go anywhere: words, `owner/repo`, `#12`, `@name`, an address |
| `.` | everything that can be done here |
| `1`-`8` | home, inbox, repositories, issues, pulls, stars, explore, gists |
| `ctrl-t` / `ctrl-w` | a new tab / close it |
| `ctrl-o`, middle or ctrl-click | open in a tab in the background |
| `<` `>`, `alt-1`-`alt-9` | go to another tab |
| `tab` | the page's next part (Code, Issues…) |
| `{` `}` | previous, next file or comment |
| `ctrl-f` | find on the page |
| `i` | the links in what is chosen |
| `y` / `o` | copy the address / open it in the browser |
| `S` | GitHub's colours, or the terminal's own |
| `?` | all keys |

The mouse works too. A page you rest on, with the mouse or the arrow keys, is loaded ahead, so it opens at once.

## Privacy

The token goes to GitHub's API only and is never shown or written. Pages are kept in `~/.cache/underhub`, readable by you only, for 30 days. Pictures from other sites come through GitHub's own proxy, as on the web.

## Tests

`cargo test` needs no network. `cargo test crawl -- --ignored` walks over the real GitHub, reading only: it follows every kind of link and writes down the request of every action without sending it. `tools/check-requests.py` checks those requests against GitHub's published API description.
