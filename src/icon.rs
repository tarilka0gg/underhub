//! GitHub's own icons (Octicons), as the Nerd Fonts have them, and what
//! stands for them where no such font is.

macro_rules! icons {
    ($($n:ident $c:literal $plain:literal),+ $(,)?) => {
        $(pub const $n: char = $c;)+
        fn other(c: char) -> Option<char> {
            Some(match c { $($c => $plain,)+ _ => return None })
        }
    };
}

icons! {
    MARK '\u{f408}' '◉', MENU '\u{f44e}' '≡', SEARCH '\u{f422}' '⌕', PLUS '\u{f44d}' '+', DOWN '\u{f44b}' '▾', INBOX '\u{f48d}' '✉',
    HOME '\u{f46d}' '⌂', REPO '\u{f401}' '▤', LOCK '\u{f456}' '▣', FORK '\u{f402}' '⑂', STAR '\u{f41e}' '☆', STARRED '\u{f51f}' '★',
    EYE '\u{f441}' '◉', CODE '\u{f44f}' '‹', ISSUE '\u{f41b}' '◉', CLOSED '\u{f41d}' '✓', SKIP '\u{f468}' '⊘', PULL '\u{f407}' '⇄',
    MERGE '\u{f419}' '⇄', PULL_CLOSED '\u{f4dc}' '⇄', DRAFT '\u{f4dd}' '◌', TALK '\u{f442}' '◍', PLAY '\u{f500}' '▷', TABLE '\u{f502}' '▦',
    SHIELD '\u{f49c}' '◈', GRAPH '\u{f437}' '∿', GEAR '\u{f423}' '✲', BOOK '\u{f405}' '▥', TAG '\u{f412}' '◇', BRANCH '\u{f418}' '⎇',
    COMMIT '\u{f417}' '◦', HISTORY '\u{f464}' '↺', DIR '\u{f4d3}' '▸', FILE '\u{f4a5}' '▫', SUBMODULE '\u{f414}' '⧉', SYMLINK '\u{f481}' '↪',
    COMMENT '\u{f41f}' '▭', CHECK '\u{f42e}' '✓', X '\u{f467}' '✗', DOT '\u{f444}' '●', CLOCK '\u{f43a}' '◌', ALERT '\u{f421}' '!',
    LINK '\u{f44c}' '∞', LAW '\u{f495}' '§', PULSE '\u{f469}' '∿', PEOPLE '\u{f4fd}' '♟', PERSON '\u{f415}' '♟', ORG '\u{f42b}' '▥',
    PENCIL '\u{f448}' '✎', COPY '\u{f4bb}' '⧉', DOWNLOAD '\u{f409}' '↓', PLACE '\u{f450}' '⌖', MAIL '\u{f42f}' '✉',
    BELL '\u{f49a}' '◔', PIN '\u{f435}' '▴', STONE '\u{f45d}' '⚑', PACKAGE '\u{f487}' '▧', ROCKET '\u{f427}' '▲',
    FLAME '\u{f490}' '▲', SMILE '\u{f4a2}' '☺', KEY '\u{f43d}' '⚷', TRASH '\u{f48e}' '✗', FILTER '\u{f4d7}' '▽',
    SORT '\u{f51a}' '⇅', DIFF '\u{f4d2}' '±', LIST '\u{f45e}' '☰', MENTION '\u{f486}' '@', GLOBE '\u{f484}' '◍', GIST '\u{f4b0}' '▫',
    WORKFLOW '\u{f52e}' '⚙', CACHE '\u{f49b}' '▤', SERVER '\u{f473}' '▤', HOOK '\u{f52d}' '⌁', ARROW '\u{f432}' '→',
    SYNC '\u{f46a}' '⟳', BLOCKED '\u{f479}' '⊘', TELESCOPE '\u{f46b}' '✦', ARCHIVE '\u{f411}' '▣', CONDUCT '\u{f4ae}' '♡',
    REVIEW '\u{f4af}' '◉', PUSH '\u{f403}' '↑', VERIFIED '\u{f4a1}' '✓', LEFT '\u{f434}' '←',
}

/// `s` with every icon as a sign any font has.
pub fn plain(s: &str) -> String {
    s.chars().map(|c| if ('\u{f400}'..='\u{f533}').contains(&c) { other(c).unwrap_or('•') } else { c }).collect()
}

/// Is there a font here that has them?
pub fn here() -> bool {
    let out = std::process::Command::new("fc-list").arg(":charset=f41b").arg("family").output();
    out.is_ok_and(|o| o.stdout.iter().any(|b| !b.is_ascii_whitespace()))
}
