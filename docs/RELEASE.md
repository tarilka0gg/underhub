GitHub in the terminal, as one file that runs on any Linux: nothing else to install but the [`gh`](https://cli.github.com) command to sign in (or set `GH_TOKEN`).

```sh
curl -L https://github.com/tarilka0gg/underhub/releases/latest/download/hub-linux-$(uname -m).tar.gz | tar xz
./hub-linux-$(uname -m)/hub
```

`hub-linux-x86_64` is for Intel and AMD, `hub-linux-aarch64` for 64-bit ARM. Pictures need a terminal with kitty graphics (underterm, Ghostty, kitty); others get text art.

This is a first version. Reading works; most changes (comment, merge, settings) match GitHub's API description but were not all tried for real yet: see [docs/GOALS.md](https://github.com/tarilka0gg/underhub/blob/master/docs/GOALS.md).
