//! Colours for code and diffs: words, strings, comments and numbers of the
//! common languages, one small scanner for all.

use crate::doc::*;

struct Lang {
    words: &'static str,
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    /// Quotes a string may run over lines in.
    long: &'static [&'static str],
    quotes: &'static str,
}

const C: &str = "auto break case catch class const constexpr continue default delete do else enum explicit extern false final finally float for friend goto if inline int long mutable namespace new nullptr NULL operator override private protected public register return short signed sizeof static struct switch template this throw true try typedef typename union unsigned using virtual void volatile while bool char double uint8_t uint16_t uint32_t uint64_t int8_t int16_t int32_t int64_t size_t ssize_t include define ifdef ifndef endif undef pragma";
const RUST: &str = "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while u8 u16 u32 u64 u128 usize i8 i16 i32 i64 i128 isize f32 f64 bool char str String Vec Option Result Some None Ok Err Box Arc Rc";
const GO: &str = "break case chan const continue default defer else fallthrough false for func go goto if import interface iota map nil package range return select struct switch true type var string int int8 int16 int32 int64 uint uint8 uint16 uint32 uint64 byte rune bool error float32 float64 any make new len cap append";
const JS: &str = "abstract any as async await boolean break case catch class const constructor continue debugger declare default delete do else enum export extends false finally for from function get if implements import in instanceof interface keyof let namespace never new null number of private protected public readonly return set static string super switch this throw true try type typeof undefined unknown var void while with yield";
const PY: &str = "False None True and as assert async await break case class continue def del elif else except finally for from global if import in is lambda match nonlocal not or pass raise return self try while with yield int str bytes list dict set tuple bool float";
const JAVA: &str = "abstract as assert boolean break by byte case catch char class companion const continue data default do double else enum extends false final finally float for fun if implements import in instanceof int interface internal is it lateinit let long native new null object open override package private protected public return sealed short static super suspend switch synchronized this throw throws transient true try val var void volatile when while String";
const SH: &str = "if then else elif fi for in do done while until case esac function return local export unset set shift exit echo printf cd test read eval exec source trap true false inherit emerge";
const RB: &str = "alias and begin break case class def defined do else elsif end ensure false for if in module next nil not or redo rescue retry return self super then true undef unless until when while yield require attr_reader attr_accessor puts local function";
const ZIG: &str = "const var fn pub return if else while for switch break continue defer errdefer try catch orelse struct enum union error comptime inline export extern test undefined null true false and or anytype void bool u8 u16 u32 u64 usize i8 i16 i32 i64 isize f32 f64 type unreachable noreturn async await";
const SQL: &str = "select from where insert into values update set delete create table drop alter index view join left right inner outer on as and or not null primary key foreign references unique default order by group having limit offset union all distinct case when then else end begin commit rollback if exists SELECT FROM WHERE INSERT INTO VALUES UPDATE SET DELETE CREATE TABLE DROP ALTER INDEX VIEW JOIN LEFT RIGHT INNER OUTER ON AS AND OR NOT NULL PRIMARY KEY FOREIGN REFERENCES UNIQUE DEFAULT ORDER BY GROUP HAVING LIMIT OFFSET UNION ALL DISTINCT CASE WHEN THEN ELSE END BEGIN COMMIT IF EXISTS";
const DATA: &str = "true false null yes no on off";
const CSS: &str = "important media import supports keyframes font-face root hover active focus before after";
const NIX: &str = "let in with rec inherit if then else import true false null assert or";

fn lang(name: &str) -> Option<Lang> {
    let slash = |words, long: &'static [&'static str], quotes| Lang { words, line: &["//"], block: Some(("/*", "*/")), long, quotes };
    let hash = |words, long: &'static [&'static str]| Lang { words, line: &["#"], block: None, long, quotes: "\"'" };
    Some(match name.to_ascii_lowercase().as_str() {
        "c" | "h" | "cc" | "cpp" | "c++" | "cxx" | "hpp" | "hh" | "cs" | "csharp" | "m" | "mm" | "cu" | "cl" | "glsl" | "hlsl" | "comp" | "frag" | "vert"
        | "d" | "ino" => slash(C, &[], "\"'"),
        "rs" | "rust" => slash(RUST, &["\""], ""),
        "go" | "golang" | "mod" => slash(GO, &["`"], "\"'"),
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "javascript" | "typescript" | "vue" | "svelte" | "json5" => slash(JS, &["`"], "\"'"),
        "java" | "kt" | "kts" | "kotlin" | "scala" | "groovy" | "gradle" | "dart" | "swift" | "php" => slash(JAVA, &["\"\"\""], "\"'"),
        "zig" | "zon" => Lang { words: ZIG, line: &["//"], block: None, long: &[], quotes: "\"'" },
        "py" | "python" | "pyi" | "bzl" | "star" => hash(PY, &["\"\"\"", "'''"]),
        "sh" | "bash" | "zsh" | "fish" | "shell" | "console" | "ebuild" | "eclass" | "dockerfile" | "containerfile" | "makefile" | "mk" | "make" | "cmake"
        | "pkgbuild" => hash(SH, &[]),
        "rb" | "ruby" | "lua" | "ex" | "exs" | "cr" | "jl" | "pl" | "perl" | "r" | "nim" => {
            let mut l = hash(RB, &[]);
            l.line = if name == "lua" { &["--"] } else { &["#"] };
            l
        }
        "sql" => Lang { words: SQL, line: &["--"], block: Some(("/*", "*/")), long: &[], quotes: "'\"" },
        "hs" | "haskell" | "elm" => Lang {
            words: "case class data deriving do else if import in infix instance let module newtype of then type where",
            line: &["--"],
            block: Some(("{-", "-}")),
            long: &[],
            quotes: "\"",
        },
        "yml" | "yaml" | "toml" | "ini" | "conf" | "cfg" | "service" | "desktop" | "properties" | "kdl" | "env" | "lock" | "gitignore" => hash(DATA, &[]),
        "json" | "jsonc" => slash(DATA, &[], "\""),
        "css" | "scss" | "less" => slash(CSS, &[], "\"'"),
        "html" | "xml" | "svg" | "xhtml" => Lang { words: "", line: &[], block: Some(("<!--", "-->")), long: &[], quotes: "\"" },
        "nix" => Lang { words: NIX, line: &["#"], block: Some(("/*", "*/")), long: &["''"], quotes: "\"" },
        "s" | "asm" => Lang {
            words: "mov add sub mul imul div push pop call ret jmp je jne jz jnz lea cmp test xor and or not shl shr section global extern",
            line: &["#", ";", "//"],
            block: Some(("/*", "*/")),
            long: &[],
            quotes: "\"",
        },
        "el" | "lisp" | "clj" | "scm" => {
            Lang { words: "def defn defun let if cond when unless lambda fn setq require", line: &[";"], block: None, long: &["\""], quotes: "" }
        }
        "diff" | "patch" => Lang { words: "", line: &[], block: None, long: &[], quotes: "" },
        _ => return None,
    })
}

/// The language of a file by its name.
pub fn of_file(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.to_ascii_lowercase().as_str() {
        "makefile" | "gnumakefile" | "kbuild" => "makefile".into(),
        "dockerfile" | "containerfile" => "dockerfile".into(),
        n if n.starts_with(".bash") || n.starts_with(".zsh") || n == "pkgbuild" || n == ".profile" => "sh".into(),
        n if n == ".gitignore" || n == ".gitattributes" || n.starts_with(".env") || n == "codeowners" => "conf".into(),
        "cmakelists.txt" => "cmake".into(),
        n => n.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_string()),
    }
}

const WORD: Rgb = [255, 123, 114];
const STR: Rgb = [165, 214, 255];
const NUM: Rgb = [121, 192, 255];
const CALL: Rgb = [210, 168, 255];
const TYPE: Rgb = [255, 166, 87];

enum In {
    Code,
    Block,
    Long(&'static str),
}

fn add(line: &mut Vec<Span>, s: &str, fg: Option<Rgb>) {
    match line.last_mut() {
        Some(l) if l.look.fg == fg => l.text.push_str(s),
        _ => line.push(Span { text: s.into(), look: Look { fg, ..Look::default() }, link: None }),
    }
}

pub fn highlight(name: &str, text: &str) -> Vec<Vec<Span>> {
    let patch = matches!(name, "diff" | "patch");
    let l = lang(name);
    let mut at = In::Code;
    text.split('\n')
        .map(|raw| {
            let raw = raw.trim_end_matches('\r').replace('\t', "    ");
            let raw: String = raw.chars().filter(|c| !c.is_control()).collect();
            let mut out = Vec::new();
            if patch {
                let fg = match raw.as_bytes().first() {
                    Some(b'+') => Some(GREEN),
                    Some(b'-') => Some(RED),
                    Some(b'@') => Some(PURPLE),
                    _ => None,
                };
                add(&mut out, &raw, fg);
                return out;
            }
            let Some(l) = &l else {
                add(&mut out, &raw, None);
                return out;
            };
            scan(&raw, l, &mut at, &mut out);
            out
        })
        .collect()
}

fn scan(raw: &str, l: &Lang, at: &mut In, out: &mut Vec<Span>) {
    let mut i = 0;
    while i < raw.len() {
        let rest = &raw[i..];
        let (end, fg) = match at {
            In::Block => {
                let close = l.block.map_or("", |b| b.1);
                match rest.find(close) {
                    Some(e) => {
                        *at = In::Code;
                        (e + close.len(), GREY)
                    }
                    None => (rest.len(), GREY),
                }
            }
            In::Long(q) => match closing(rest, q) {
                Some(e) => {
                    *at = In::Code;
                    (e, STR)
                }
                None => (rest.len(), STR),
            },
            In::Code => {
                // (# in the middle of a word is no comment in a shell)
                let start = i == 0 || raw[..i].ends_with(char::is_whitespace) || !l.line.contains(&"#");
                if start && l.line.iter().any(|c| rest.starts_with(c)) {
                    (rest.len(), GREY)
                } else if let Some((open, _)) = l.block.filter(|b| rest.starts_with(b.0)) {
                    add(out, open, Some(GREY));
                    i += open.len();
                    *at = In::Block;
                    continue;
                } else if let Some(q) = l.long.iter().find(|q| rest.starts_with(**q)) {
                    add(out, q, Some(STR));
                    i += q.len();
                    *at = In::Long(q);
                    continue;
                } else {
                    let ch = rest.chars().next().unwrap_or(' ');
                    if l.quotes.contains(ch) {
                        let e = closing(&rest[1..], &rest[..1]).map_or(rest.len(), |e| e + 1);
                        (e, STR)
                    } else if ch.is_ascii_digit() {
                        (rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.')).unwrap_or(rest.len()), NUM)
                    } else if ch.is_alphabetic() || ch == '_' {
                        let e = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
                        let word = &rest[..e];
                        if l.words.split(' ').any(|w| w == word) {
                            (e, WORD)
                        } else if rest[e..].starts_with('(') || rest[e..].starts_with("!(") {
                            (e, CALL)
                        } else if ch.is_uppercase() && word.chars().any(char::is_lowercase) {
                            (e, TYPE)
                        } else {
                            add(out, word, None);
                            i += e;
                            continue;
                        }
                    } else {
                        add(out, &rest[..ch.len_utf8()], None);
                        i += ch.len_utf8();
                        continue;
                    }
                }
            }
        };
        add(out, &rest[..end], Some(fg));
        i += end;
    }
}

/// The end of a string, past its quote; a backslash takes the next letter.
fn closing(s: &str, q: &str) -> Option<usize> {
    let mut skip = false;
    for (i, ch) in s.char_indices() {
        if skip {
            skip = false;
        } else if ch == '\\' {
            skip = true;
        } else if s[i..].starts_with(q) {
            return Some(i + q.len());
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Both,
    Old,
    New,
    Hunk,
}

pub struct DiffLine {
    pub side: Side,
    pub old: u32,
    pub new: u32,
    pub text: String,
}

/// A file's `patch` as GitHub gives it.
pub fn patch(text: &str) -> Vec<DiffLine> {
    let (mut old, mut new) = (0, 0);
    let mut out = Vec::new();
    for l in text.lines() {
        let (side, text) = match l.as_bytes().first() {
            Some(b'@') => {
                let mut n = l.split(' ').filter_map(|p| p.strip_prefix(['-', '+'])).filter_map(|p| p.split(',').next()?.parse::<u32>().ok());
                (old, new) = (n.next().unwrap_or(1), n.next().unwrap_or(1));
                out.push(DiffLine { side: Side::Hunk, old, new, text: l.into() });
                continue;
            }
            Some(b'+') => (Side::New, &l[1..]),
            Some(b'-') => (Side::Old, &l[1..]),
            Some(b'\\') => continue,
            _ => (Side::Both, l.get(1..).unwrap_or("")),
        };
        out.push(DiffLine { side, old, new, text: text.into() });
        old += u32::from(side != Side::New);
        new += u32::from(side != Side::Old);
    }
    out
}

/// One line of a diff: numbers, sign, coloured code.
pub fn diff_block(l: &DiffLine, lang: &str) -> Block {
    if l.side == Side::Hunk {
        return Block::Raw { gutter: vec![], spans: vec![c(l.text.clone(), [121, 192, 255])], bg: Some([22, 32, 48]), indent: 0 };
    }
    let n = |on: bool, n: u32| if on { format!("{n:>5}") } else { "     ".into() };
    let (sign, fg, bg) = match l.side {
        Side::New => ("+", GREEN, Some([18, 45, 32])),
        Side::Old => ("-", RED, Some([58, 26, 30])),
        _ => (" ", GREY, None),
    };
    let gutter = vec![c(format!("{}{} ", n(l.side != Side::New, l.old), n(l.side != Side::Old, l.new)), FAINT), c(format!("{sign} "), fg)];
    let spans = highlight(lang, &l.text).into_iter().next().unwrap_or_default();
    Block::Raw { gutter, spans, bg, indent: 0 }
}

/// A line of a log: escape codes as colours.
pub fn ansi(s: &str) -> Vec<Span> {
    const BASIC: [Rgb; 8] = [[110, 118, 129], RED, GREEN, YELLOW, BLUE, PURPLE, [57, 197, 207], [201, 209, 217]];
    let mut out = Vec::new();
    let mut look = Look::default();
    let mut rest = s;
    while let Some(i) = rest.find('\x1b') {
        if i > 0 {
            out.push(Span { text: rest[..i].into(), look, link: None });
        }
        let after = &rest[i + 1..];
        let Some(body) = after.strip_prefix('[') else {
            rest = after;
            continue;
        };
        let end = body.find(|c: char| ('@'..='~').contains(&c)).unwrap_or(body.len());
        if body[end..].starts_with('m') {
            let n: Vec<u16> = body[..end].split(';').map(|p| p.parse().unwrap_or(0)).collect();
            let mut k = 0;
            while k < n.len() {
                match n[k] {
                    0 => look = Look::default(),
                    1 => look.bold = true,
                    3 => look.italic = true,
                    4 => look.under = true,
                    22 => look.bold = false,
                    39 => look.fg = None,
                    x @ (30..=37 | 90..=97) => look.fg = Some(BASIC[usize::from(x % 10)]),
                    38 if n.get(k + 1) == Some(&2) && n.len() > k + 4 => {
                        look.fg = Some([n[k + 2] as u8, n[k + 3] as u8, n[k + 4] as u8]);
                        k += 4;
                    }
                    38 | 48 => k += 2,
                    _ => {}
                }
                k += 1;
            }
        }
        rest = body.get(end + 1..).unwrap_or("");
    }
    if !rest.is_empty() {
        out.push(Span { text: rest.into(), look, link: None });
    }
    for s in &mut out {
        s.text = s.text.replace('\t', "    ").chars().filter(|c| !c.is_control()).collect();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(lang: &str, s: &str) -> Vec<(String, Option<Rgb>)> {
        highlight(lang, s).concat().into_iter().map(|s| (s.text, s.look.fg)).collect()
    }

    #[test]
    fn words_strings_comments() {
        let k = kinds("rs", "let x = \"a\\\"b\"; // hi");
        assert!(k.contains(&("let".into(), Some(WORD))) && k.contains(&("\"a\\\"b\"".into(), Some(STR))) && k.contains(&("// hi".into(), Some(GREY))), "{k:?}");
        // a comment over lines, and text of no known language as it is
        assert_eq!(highlight("c", "/* a\nb */ int")[1][0].look.fg, Some(GREY));
        assert_eq!(kinds("", "let x"), [("let x".into(), None)]);
        assert_eq!(of_file("a/Makefile"), "makefile");
    }

    #[test]
    fn a_patch_counts_its_lines() {
        let p = patch("@@ -3,2 +3,3 @@ fn\n a\n-b\n+c\n+d\n\\ No newline");
        let n: Vec<_> = p.iter().map(|l| (l.side, l.old, l.new)).collect();
        assert_eq!(n, [(Side::Hunk, 3, 3), (Side::Both, 3, 3), (Side::Old, 4, 4), (Side::New, 5, 4), (Side::New, 5, 5)]);
    }

    #[test]
    fn logs_keep_colours_only() {
        let s = ansi("\x1b[32mok\x1b[0m \x1b[2Kx\x07");
        assert_eq!((s[0].text.as_str(), s[0].look.fg), ("ok", Some(GREEN)));
        assert!(s.iter().all(|s| !s.text.contains(['\x1b', '\x07'])));
    }
}
