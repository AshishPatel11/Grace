//! Colours for code in the file view (fileview.rs).
//!
//! A small hand-written reader: one line in, its coloured pieces out, plus what the line
//! leaves open (a comment, a long string...) for the next line. It knows words, strings,
//! comments and numbers, not grammar: that is enough to read code, costs no library, and
//! takes about 10 ms per megabyte.

use std::collections::HashSet;
use std::sync::OnceLock;

/// What a piece of text is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum K {
    Comment,
    Str,
    Num,
    Kw,
    Call,
    Type,
    /// `<div`, `[section]`
    Tag,
    /// The name in `name: value`, `name = value`, `name="value"`.
    Key,
    // Markdown.
    Head,
    Bold,
    Italic,
    Code,
    Link,
    Quote,
    /// Signs that only give structure (`#`, `**`, `|`, the backticks of `code`).
    Mark,
    /// Quiet, but you do read it: list signs, a link's address, the line that starts a code block.
    Soft,
}

/// A coloured piece of a line: from byte, to byte.
pub type Piece = (u32, u32, K);

/// What we are inside of at the start of a line.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct St {
    /// 0 nothing, 1 block comment, 2 `template`, 3 """, 4 ''', 5 "...", 6 r#"..."#,
    /// 7 inside an HTML tag, 8 <!-- comment, 9 '...' over lines.
    open: u8,
    depth: u8,
    hashes: u8,
    /// `${` inside templates: open braces at each level.
    nest: [u8; 4],
    lvl: u8,
    /// Another language inside this one (<script>, a ``` block): its number + 1.
    embed: u8,
    /// HTML: what the tag being read starts. Markdown: the fence sign (` or ~).
    pend: u8,
}

impl St {
    /// Inside a ``` block of a Markdown file.
    pub fn in_fence(&self) -> bool {
        self.embed != 0
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Code,
    Html,
    Markdown,
}

struct Lang {
    name: &'static str,
    ext: &'static [&'static str],
    mode: Mode,
    kw: HashSet<&'static str>,
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    /// Block comments can hold block comments.
    nest: bool,
    /// `...` with ${...} inside (JS), or plain raw text (Go).
    tick: u8,
    triple: bool,
    /// "..." and '...' can go on over lines.
    ml_dq: bool,
    ml_sq: bool,
    rust: bool,
    regex: bool,
    nocase: bool,
    jsx: bool,
    /// $name is a variable.
    dollar: bool,
    /// Names can hold "-" (CSS, YAML).
    dash: bool,
    /// The sign after a name that makes it a key (0 = none).
    key: u8,
    /// `[section]` lines.
    section: bool,
    /// `#include` lines.
    pre: bool,
    css: bool,
}

const BASE: fn(&'static str, &'static [&'static str], &'static str) -> Lang = |name, ext, kw| Lang {
    name,
    ext,
    mode: Mode::Code,
    kw: kw.split_whitespace().collect(),
    line: &["//"],
    block: Some(("/*", "*/")),
    nest: false,
    tick: 0,
    triple: false,
    ml_dq: false,
    ml_sq: false,
    rust: false,
    regex: false,
    nocase: false,
    jsx: false,
    dollar: false,
    dash: false,
    key: 0,
    section: false,
    pre: false,
    css: false,
};

const JS_KW: &str = "const let var function return if else for while do switch case break continue new class extends implements interface type enum import export from default async await try catch finally throw typeof instanceof in of as public private protected static readonly declare namespace module this super null undefined true false void any string number boolean never unknown keyof delete yield get set satisfies abstract infer is";
const PLAIN: u8 = 255;

fn langs() -> &'static [Lang] {
    static L: OnceLock<Vec<Lang>> = OnceLock::new();
    L.get_or_init(|| {
        let b = BASE;
        vec![
            // 0 and 1 are used inside HTML files.
            Lang { tick: 1, regex: true, ..b("TypeScript", &["ts", "js", "mjs", "cjs", "mts", "cts"], JS_KW) },
            Lang { css: true, dash: true, ..b("CSS", &["css", "scss", "sass", "less"], "and or not only from to") },
            Lang { tick: 1, regex: true, jsx: true, ..b("React", &["tsx", "jsx"], JS_KW) },
            Lang { nest: true, ml_dq: true, rust: true, ..b("Rust", &["rs"], "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while bool char f32 f64 i8 i16 i32 i64 i128 isize str u8 u16 u32 u64 u128 usize") },
            Lang { triple: true, line: &["#"], block: None, ..b("Python", &["py", "pyi", "pyw"], "False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield match case self") },
            Lang { ml_dq: true, ml_sq: true, line: &["//", "#"], dollar: true, ..b("PHP", &["php"], "abstract and array as break callable case catch class clone const continue declare default do echo else elseif enum extends final finally fn for foreach function global if implements include instanceof interface match namespace new null or private protected public readonly require require_once return static switch throw trait true false try use var while yield") },
            Lang { ml_sq: true, nocase: true, line: &["--"], ..b("SQL", &["sql"], "select from where insert into values update set delete create table alter drop index view join left right inner outer full on as and or not null is in exists between like order by group having limit offset union all distinct case when then else end primary key foreign references default unique constraint begin commit rollback returning with if text int integer bigint boolean timestamp varchar uuid jsonb function trigger policy grant to for using check add column true false") },
            Lang { key: b':', dash: true, line: &["#"], block: None, ..b("YAML", &["yaml", "yml"], "true false null yes no on off") },
            Lang { key: b'=', dash: true, triple: true, section: true, line: &["#", ";"], block: None, ..b("TOML", &["toml", "ini", "cfg", "conf", "env", "properties", "editorconfig", "gitconfig"], "true false") },
            Lang { key: b':', ..b("JSON", &["json", "jsonc", "json5", "jsonl", "webmanifest", "map"], "true false null") },
            Lang { tick: 2, ..b("Go", &["go"], "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var nil true false iota string int int8 int16 int32 int64 uint uint8 uint16 uint32 uint64 byte rune float32 float64 bool error any") },
            Lang { triple: true, ..b("Java", &["java", "kt", "kts", "scala", "groovy", "gradle"], "abstract as assert boolean break byte case catch char class companion const continue data default do double else enum extends final finally float for fun if implements import in instanceof int interface internal is lateinit let long native new null object open operator override package private protected public return sealed short static super suspend switch synchronized this throw throws transient true false try typealias val var void volatile when where while") },
            Lang { pre: true, ..b("C", &["c", "h", "cc", "cpp", "cxx", "hpp", "hh", "ino", "m", "mm"], "alignas auto bool break case catch char class const constexpr continue default delete do double else enum explicit extern false final float for friend goto if inline int long mutable namespace new noexcept nullptr NULL operator override private protected public register return short signed sizeof static struct switch template this throw true try typedef typename union unsigned using virtual void volatile while size_t") },
            Lang { pre: true, triple: true, ..b("C#", &["cs"], "abstract as async await base bool break byte case catch char class const continue decimal default delegate do double else enum event explicit extern false finally fixed float for foreach get if implicit in init int interface internal is lock long namespace new null object operator out override params private protected public readonly record ref return sbyte sealed set short sizeof static string struct switch this throw true try typeof uint ulong using var virtual void volatile where while yield") },
            Lang { triple: true, nest: true, ..b("Swift", &["swift", "dart"], "actor any as async await break case catch class const continue default defer do dynamic else enum extends extension factory fallthrough false final for func guard if implements import in init inout internal is late lazy let library mixin mutating new nil null open operator override part private protocol public repeat required rethrows return self Self static struct subscript super switch this throw throws true try typealias var void weak where while with yield") },
            Lang { line: &["#"], block: None, ..b("Ruby", &["rb", "rake", "gemspec", "ex", "exs", "cr"], "alias and begin break case class def defmodule defp defined do else elsif end ensure false for if in module next nil not or private redo require rescue retry return self super then true undef unless until use when while yield") },
            Lang { line: &["--"], block: None, ..b("Lua", &["lua"], "and break do else elseif end false for function goto if in local nil not or repeat return then true until while") },
            Lang { dollar: true, ml_dq: true, ml_sq: true, line: &["#"], block: None, ..b("Shell", &["sh", "bash", "zsh", "fish"], "if then else elif fi for in do done while until case esac function return export local readonly declare unset shift exit break continue source alias set trap eval exec echo cd") },
            Lang { dollar: true, dash: true, ml_dq: true, ml_sq: true, nocase: true, line: &["#"], block: Some(("<#", "#>")), ..b("PowerShell", &["ps1", "psm1", "psd1"], "begin break catch class continue data do dynamicparam else elseif end enum exit filter finally for foreach from function if in param process return switch throw trap try until using while") },
            Lang { nocase: true, line: &["rem ", "::"], block: None, ..b("Batch", &["bat", "cmd"], "call cd copy del do echo else endlocal errorlevel exist exit for goto if in not off on pause popd pushd set setlocal shift start") },
            Lang { nocase: true, line: &["#"], block: None, ..b("Dockerfile", &["dockerfile", "containerfile"], "add arg cmd copy entrypoint env expose from as healthcheck label onbuild run shell stopsignal user volume workdir") },
            Lang { dollar: true, line: &["#"], block: None, ..b("Makefile", &["makefile", "mk", "cmake"], "ifeq ifneq ifdef ifndef else endif include define endef export override") },
            Lang { triple: true, line: &["#", "//"], block: None, ..b("Schema", &["graphql", "gql", "prisma", "proto", "tf", "hcl"], "type input enum interface union scalar query mutation subscription fragment on implements extend schema directive model datasource generator syntax package import message service rpc returns repeated optional required oneof map reserved option string int32 int64 uint32 uint64 bool bytes double float true false null resource variable output module provider data locals") },
            Lang { mode: Mode::Html, ..b("HTML", &["html", "htm", "xml", "svg", "vue", "svelte", "astro", "xaml", "csproj", "props", "targets", "plist", "hbs", "ejs"], "") },
            Lang { mode: Mode::Markdown, ..b("Markdown", &["md", "mdx", "markdown", "mdc"], "") },
        ]
    })
}

/// The language of a file, by its name. None = plain text.
pub fn lang_of(path: &str) -> Option<u8> {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path).to_ascii_lowercase();
    // ".env.local", "Dockerfile.dev" and "Makefile" have their kind in front.
    let kind = if name.starts_with(".env") {
        "env"
    } else if name.starts_with("dockerfile") {
        "dockerfile"
    } else if name == "cargo.lock" || name == "poetry.lock" || name == "uv.lock" {
        "toml"
    } else {
        name.rsplit_once('.').map_or(name.as_str(), |(_, e)| e)
    };
    by_kind(kind)
}

fn by_kind(kind: &str) -> Option<u8> {
    langs().iter().position(|l| l.ext.contains(&kind)).map(|i| i as u8)
}

pub fn lang_name(id: u8) -> &'static str {
    langs().get(id as usize).map_or("", |l| l.name)
}

pub fn is_markdown(id: Option<u8>) -> bool {
    id.and_then(|i| langs().get(i as usize)).is_some_and(|l| l.mode == Mode::Markdown)
}

/// Reads one line. `st`: what the lines before left open. Returns what this one leaves open.
pub fn lex(id: u8, s: &str, st: St, out: &mut Vec<Piece>) -> St {
    out.clear();
    let Some(l) = langs().get(id as usize) else { return st };
    match l.mode {
        Mode::Code => code(l, s, 0, st, out),
        Mode::Html => html(s, st, out),
        Mode::Markdown => markdown(s, st, out),
    }
}

/// The end of `end` in `b` from `i` on ("\\" skips a character when `esc`).
fn until(b: &[u8], mut i: usize, end: &[u8], esc: bool) -> Option<usize> {
    while i < b.len() {
        if esc && b[i] == b'\\' {
            i += 2;
            continue;
        }
        if b[i..].starts_with(end) {
            return Some(i + end.len());
        }
        i += 1;
    }
    None
}

fn starts_nocase(b: &[u8], what: &str) -> bool {
    b.len() >= what.len() && b[..what.len()].eq_ignore_ascii_case(what.as_bytes())
}

/// Code: reads `s`, which starts at byte `at` of its line.
fn code(l: &Lang, s: &str, at: usize, mut st: St, out: &mut Vec<Piece>) -> St {
    let b = s.as_bytes();
    let n = b.len();
    let mut i = 0;
    // The last thing read, as one sign: tells a "/" that divides from one that starts a
    // regex. 0 = start of the line, 'a' = a name.
    let mut prev = 0u8;
    // Nothing but spaces so far.
    let mut first = true;
    let mut put = |a: usize, e: usize, k: K| {
        if e > a {
            out.push(((at + a) as u32, (at + e) as u32, k));
        }
    };
    if l.section && st.open == 0 && s.trim_start().starts_with('[') {
        put(0, n, K::Tag);
        return st;
    }
    while i < n {
        let a = i;
        match st.open {
            1 => {
                let (open, close) = l.block.unwrap_or(("/*", "*/"));
                while i < n {
                    if b[i..].starts_with(close.as_bytes()) {
                        i += close.len();
                        st.depth = st.depth.saturating_sub(1);
                        if st.depth == 0 {
                            st.open = 0;
                            break;
                        }
                    } else if l.nest && b[i..].starts_with(open.as_bytes()) {
                        st.depth = st.depth.saturating_add(1);
                        i += open.len();
                    } else {
                        i += 1;
                    }
                }
                put(a, i, K::Comment);
                continue;
            }
            2 => {
                while i < n {
                    match b[i] {
                        b'\\' if l.tick == 1 => i += 2,
                        b'`' => {
                            i += 1;
                            st.open = 0;
                            break;
                        }
                        b'$' if l.tick == 1 && b.get(i + 1) == Some(&b'{') && st.lvl < 4 => {
                            i += 2;
                            st.nest[st.lvl as usize] = 0;
                            st.lvl += 1;
                            st.open = 0;
                            break;
                        }
                        _ => i += 1,
                    }
                }
                i = i.min(n);
                put(a, i, K::Str);
                prev = if b[i - 1] == b'{' { b'{' } else { b'"' };
                continue;
            }
            3..=6 | 9 => {
                let close = format!("\"{}", "#".repeat(st.hashes as usize));
                let (end, esc): (&[u8], bool) = match st.open {
                    3 => (b"\"\"\"", true),
                    4 => (b"'''", true),
                    5 => (b"\"", !l.css),
                    9 => (b"'", l.name != "Shell"),
                    _ => (close.as_bytes(), false),
                };
                match until(b, i, end, esc) {
                    Some(p) => {
                        i = p;
                        st.open = 0;
                    }
                    None => i = n,
                }
                put(a, i, K::Str);
                prev = b'"';
                continue;
            }
            _ => {}
        }
        let c = b[i];
        if c == b' ' || c == b'\t' {
            i += 1;
            continue;
        }
        let was_first = std::mem::replace(&mut first, false);
        // "#" starts a comment only at the start of a word ("$#", "a#b" do not).
        let word_start = i == 0 || matches!(b[i - 1], b' ' | b'\t' | b';' | b'(' | b')' | b'{' | b'}' | b',');
        let comment = l.line.iter().any(|x| {
            let hit = if l.nocase { starts_nocase(&b[i..], x) } else { b[i..].starts_with(x.as_bytes()) };
            hit && match x.as_bytes()[0] {
                b'#' | b';' => word_start,
                // "http://" in a config file is not a comment.
                b'/' => i == 0 || b[i - 1] != b':',
                _ => l.name != "Batch" || was_first,
            }
        });
        if comment {
            put(a, n, K::Comment);
            break;
        }
        if let Some((open, _)) = l.block {
            if b[i..].starts_with(open.as_bytes()) {
                st.open = 1;
                st.depth = 1;
                i += open.len();
                put(a, i, K::Comment);
                continue;
            }
        }
        if l.pre && c == b'#' && was_first {
            i += 1;
            while i < n && (b[i] == b' ' || b[i].is_ascii_alphabetic()) {
                i += 1;
            }
            put(a, i, K::Kw);
            prev = b'(';
            continue;
        }
        if st.lvl > 0 && c == b'{' {
            let d = &mut st.nest[st.lvl as usize - 1];
            *d = d.saturating_add(1);
        }
        if st.lvl > 0 && c == b'}' {
            let d = &mut st.nest[st.lvl as usize - 1];
            if *d == 0 {
                st.lvl -= 1;
                st.open = 2;
                i += 1;
                put(a, i, K::Str);
                continue;
            }
            *d -= 1;
        }
        if l.tick > 0 && c == b'`' {
            st.open = 2;
            i += 1;
            put(a, i, K::Str);
            continue;
        }
        if l.triple && (b[i..].starts_with(b"\"\"\"") || b[i..].starts_with(b"'''")) {
            st.open = if c == b'"' { 3 } else { 4 };
            i += 3;
            put(a, i, K::Str);
            continue;
        }
        if l.rust && c == b'r' && prev != b'a' {
            let h = b[i + 1..].iter().take_while(|x| **x == b'#').count();
            if b.get(i + 1 + h) == Some(&b'"') {
                st.open = 6;
                st.hashes = h as u8;
                i += h + 2;
                put(a, i, K::Str);
                continue;
            }
        }
        if l.rust && c == b'\'' {
            // 'a' is a letter, 'a without the end is a lifetime.
            let e = if b.get(i + 1) == Some(&b'\\') {
                until(b, i + 3, b"'", false)
            } else {
                s[i + 1..].chars().next().map(|ch| i + 1 + ch.len_utf8()).filter(|p| b.get(*p) == Some(&b'\'')).map(|p| p + 1)
            };
            i = e.unwrap_or(i + 1);
            if e.is_some() {
                put(a, i, K::Str);
            }
            prev = b'\'';
            continue;
        }
        if (c == b'"' && l.ml_dq) || (c == b'\'' && l.ml_sq) {
            st.open = if c == b'"' { 5 } else { 9 };
            st.hashes = 0;
            i += 1;
            put(a, i, K::Str);
            continue;
        }
        if c == b'"' || c == b'\'' {
            // In JSX text an apostrophe ("don't") is not a string.
            if (l.jsx || l.key != 0) && c == b'\'' && prev == b'a' {
                i += 1;
                prev = c;
                continue;
            }
            let e = until(b, i + 1, &[c], true);
            i = e.unwrap_or(if l.jsx { i + 1 } else { n }).min(n);
            if e.is_some() || !l.jsx {
                // "name": in JSON is a key.
                let key = l.key == b':' && s[i..].trim_start().starts_with(':');
                put(a, i, if key { K::Key } else { K::Str });
            }
            prev = c;
            continue;
        }
        if l.regex
            && c == b'/'
            && matches!(prev, 0 | b'(' | b',' | b'=' | b':' | b'[' | b'!' | b'&' | b'|' | b'?' | b'{' | b'}' | b';' | b'>')
            && !(l.jsx && (prev == b'>' || b.get(i + 1) == Some(&b'>')))
        {
            let mut j = i + 1;
            let mut class = false;
            while j < n {
                match b[j] {
                    b'\\' => j += 1,
                    b'[' => class = true,
                    b']' => class = false,
                    b'/' if !class => break,
                    _ => {}
                }
                j += 1;
            }
            if j < n {
                j += 1;
                while j < n && b[j].is_ascii_alphabetic() {
                    j += 1;
                }
                i = j;
                put(a, i, K::Str);
                prev = b'/';
                continue;
            }
        }
        // <Button, </div: a tag. "a < b" and "Vec<u8>" are not.
        if l.jsx && c == b'<' && (i == 0 || b.get(i + 1) == Some(&b'/') || !b[i - 1].is_ascii_alphanumeric()) {
            let mut j = i + 1;
            if b.get(j) == Some(&b'/') {
                j += 1;
            }
            if b.get(j).is_some_and(|x| x.is_ascii_alphabetic()) {
                while j < n && (b[j].is_ascii_alphanumeric() || matches!(b[j], b'.' | b'-' | b'_')) {
                    j += 1;
                }
                i = j;
                put(a, i, K::Tag);
                prev = b'a';
                continue;
            }
        }
        if l.css && matches!(c, b'#' | b'.' | b'@') {
            i += 1;
            while i < n && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'-' | b'_')) {
                i += 1;
            }
            let hex = c == b'#' && matches!(i - a - 1, 3 | 4 | 6 | 8) && b[a + 1..i].iter().all(|x| x.is_ascii_hexdigit());
            if i - a > 1 {
                put(a, i, if c == b'@' { K::Kw } else if hex { K::Num } else { K::Type });
            }
            prev = b'a';
            continue;
        }
        if l.dollar && c == b'$' {
            i += 1;
            if b.get(i) == Some(&b'{') {
                i = until(b, i, b"}", false).unwrap_or(n);
            } else {
                while i < n && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
            }
            put(a, i, K::Type);
            prev = b'a';
            continue;
        }
        if c.is_ascii_digit() {
            while i < n && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || (l.css && b[i] == b'%') || (b[i] == b'.' && b.get(i + 1).is_some_and(|x| x.is_ascii_digit()))) {
                i += 1;
            }
            put(a, i, K::Num);
            prev = b'0';
            continue;
        }
        let in_name = |x: u8| x.is_ascii_alphanumeric() || x == b'_' || (x == b'$' && !l.dollar) || x >= 0x80 || (l.dash && x == b'-');
        if in_name(c) {
            while i < n && in_name(b[i]) {
                i += 1;
            }
            let w = &s[a..i];
            let kw = if l.nocase { l.kw.contains(w.to_ascii_lowercase().as_str()) } else { l.kw.contains(w) };
            let next = b.get(i).copied().unwrap_or(0);
            // "name: value", but not the "http:" of an address.
            let is_key = |sign: u8| {
                let r = s[i..].trim_start().as_bytes();
                r.first() == Some(&sign) && (sign != b':' || matches!(r.get(1), None | Some(b' ' | b'\t')))
            };
            if l.key != 0 && is_key(l.key) && (l.key == b':' || was_first) {
                put(a, i, K::Key);
            } else if l.css {
                if next == b'(' {
                    put(a, i, K::Call);
                } else if next == b':' && !s[i..].contains('{') {
                    put(a, i, K::Key);
                } else if kw {
                    put(a, i, K::Kw);
                } else if w.starts_with("--") {
                    put(a, i, K::Type);
                }
            } else if kw && prev != b'.' {
                put(a, i, K::Kw);
            } else if next == b'(' || (l.rust && next == b'!' && b.get(i + 1) != Some(&b'=')) {
                put(a, i, K::Call);
            } else if l.jsx && next == b'=' && matches!(b.get(i + 1), Some(b'"' | b'{' | b'\'')) {
                put(a, i, K::Key);
            } else if c.is_ascii_uppercase() && l.key == 0 {
                put(a, i, K::Type);
            }
            prev = if kw { b'(' } else { b'a' };
            continue;
        }
        prev = c;
        i += 1;
    }
    st
}

/// HTML, XML, Vue...: tags, attributes, comments, and the code in <script> and <style>.
fn html(s: &str, mut st: St, out: &mut Vec<Piece>) -> St {
    let b = s.as_bytes();
    let n = b.len();
    let mut i = 0;
    while i < n {
        let a = i;
        if st.embed != 0 {
            // Up to </script> or </style>, whatever the code in it left open.
            let end = if st.embed == 1 { "</script" } else { "</style" };
            let e = (i..n).find(|&k| b[k] == b'<' && starts_nocase(&b[k..], end));
            let inner = St { embed: 0, pend: 0, ..st };
            let after = code(&langs()[st.embed as usize - 1], &s[i..e.unwrap_or(n)], i, inner, out);
            match e {
                Some(e) => {
                    st = St::default();
                    i = e;
                }
                None => return St { embed: st.embed, ..after },
            }
            continue;
        }
        match st.open {
            8 => {
                let e = until(b, i, b"-->", false);
                i = e.unwrap_or(n);
                if e.is_some() {
                    st.open = 0;
                }
                out.push((a as u32, i as u32, K::Comment));
            }
            7 => match b[i] {
                b'>' => {
                    i += 1;
                    out.push((a as u32, i as u32, K::Tag));
                    st = St { embed: if a > 0 && b[a - 1] == b'/' { 0 } else { st.pend }, ..St::default() };
                }
                q @ (b'"' | b'\'') => {
                    i = until(b, i + 1, &[q], false).unwrap_or(n);
                    out.push((a as u32, i as u32, K::Str));
                }
                b'/' => {
                    i += 1;
                    out.push((a as u32, i as u32, K::Tag));
                }
                c if c.is_ascii_alphabetic() || matches!(c, b'@' | b':' | b'#' | b'_') => {
                    while i < n && !matches!(b[i], b' ' | b'\t' | b'=' | b'>' | b'/') {
                        i += 1;
                    }
                    out.push((a as u32, i as u32, K::Key));
                }
                _ => i += 1,
            },
            _ => {
                if b[i..].starts_with(b"<!--") {
                    st.open = 8;
                    continue;
                }
                let j = if b.get(i + 1) == Some(&b'/') { i + 2 } else { i + 1 };
                if b[i] == b'<' && b.get(j).is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'!' | b'?')) {
                    i = j + 1;
                    while i < n && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'-' | b':' | b'.' | b'_')) {
                        i += 1;
                    }
                    let name = &s[j..i];
                    st.open = 7;
                    st.pend = match name {
                        _ if j > a + 1 => 0,
                        x if x.eq_ignore_ascii_case("script") => 1,
                        x if x.eq_ignore_ascii_case("style") => 2,
                        _ => 0,
                    };
                    out.push((a as u32, i as u32, K::Tag));
                } else {
                    i += 1;
                }
            }
        }
    }
    st
}

fn markdown(s: &str, mut st: St, out: &mut Vec<Piece>) -> St {
    let n = s.len();
    let t = s.trim_start();
    let ind = n - t.len();
    let fence = |c: char| t.starts_with(&c.to_string().repeat(3));
    if st.embed != 0 {
        if fence(st.pend as char) && t.trim_matches(st.pend as char).trim().is_empty() {
            out.push((0, n as u32, K::Mark));
            return St::default();
        }
        if let Some(l) = langs().get(st.embed as usize - 1).filter(|l| st.embed != PLAIN && l.mode == Mode::Code) {
            let after = code(l, s, 0, St { embed: 0, pend: 0, ..st }, out);
            return St { embed: st.embed, pend: st.pend, ..after };
        }
        return st;
    }
    for c in ['`', '~'] {
        if fence(c) {
            let word = t.trim_start_matches(c).trim().split([' ', '{', ',']).next().unwrap_or("").to_ascii_lowercase();
            let kind = match word.as_str() {
                "typescript" | "javascript" | "node" => "ts",
                "rust" => "rs",
                "python" => "py",
                "shell" | "console" => "sh",
                "powershell" | "pwsh" => "ps1",
                "csharp" => "cs",
                "golang" => "go",
                w => w,
            };
            st.embed = by_kind(kind).map_or(PLAIN, |i| i + 1);
            st.pend = c as u8;
            out.push((0, n as u32, K::Soft));
            return st;
        }
    }
    let mut from = ind;
    let hashes = t.bytes().take_while(|c| *c == b'#').count();
    if (1..=6).contains(&hashes) && t.as_bytes().get(hashes) == Some(&b' ') {
        out.push((ind as u32, (ind + hashes) as u32, K::Mark));
        out.push(((ind + hashes) as u32, n as u32, K::Head));
        return st;
    }
    if t.len() >= 3 && ["-", "*", "_"].iter().any(|c| t.replace(' ', "").trim_matches(|x: char| c.contains(x)).is_empty()) {
        out.push((0, n as u32, K::Mark));
        return st;
    }
    if t.starts_with('>') {
        out.push((ind as u32, ind as u32 + 1, K::Mark));
        out.push((ind as u32 + 1, n as u32, K::Quote));
        return st;
    }
    if let Some(m) = list_mark(t) {
        out.push((ind as u32, (ind + m) as u32, K::Soft));
        from += m;
    }
    // The line under a table's names.
    if t.starts_with('|') && t.contains('-') && t.bytes().all(|c| matches!(c, b'|' | b'-' | b':' | b' ')) {
        out.push((ind as u32, n as u32, K::Mark));
        return st;
    }
    inline(s, from, t.starts_with('|'), out);
    st
}

/// The length of a list sign at the start of a line: "- ", "* ", "12. ", with its "[x] ".
pub fn list_mark(t: &str) -> Option<usize> {
    let b = t.as_bytes();
    let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
    let mut m = if matches!(b.first(), Some(b'-' | b'*' | b'+')) {
        1
    } else if (1..=4).contains(&digits) && matches!(b.get(digits), Some(b'.' | b')')) {
        digits + 1
    } else {
        return None;
    };
    if b.get(m) != Some(&b' ') {
        return None;
    }
    m += 1;
    if b.get(m) == Some(&b'[') && b.get(m + 2) == Some(&b']') && b.get(m + 3) == Some(&b' ') {
        m += 4;
    }
    Some(m)
}

/// Bold, italic, `code` and links inside a line of Markdown.
fn inline(s: &str, mut i: usize, table: bool, out: &mut Vec<Piece>) {
    let b = s.as_bytes();
    let n = b.len();
    while i < n {
        let a = i;
        let edge = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] >= 0x80);
        match b[i] {
            b'\\' => i += 2,
            b'`' => {
                let k = b[i..].iter().take_while(|c| **c == b'`').count();
                match until(b, i + k, &b[i..i + k], false) {
                    Some(e) => {
                        i = e;
                        out.push((a as u32, (a + k) as u32, K::Mark));
                        out.push(((a + k) as u32, (e - k) as u32, K::Code));
                        out.push(((e - k) as u32, e as u32, K::Mark));
                    }
                    None => i += k,
                }
            }
            c @ (b'*' | b'_') if b.get(i + 1).is_some_and(|x| *x != b' ') && (c == b'*' || edge) => {
                let two = b[i + 1] == c;
                let sign = [c, c];
                let sign = if two { &sign[..] } else { &sign[..1] };
                match until(b, i + sign.len(), sign, true).filter(|e| b[e - sign.len() - 1] != b' ' && *e > a + 2 * sign.len()) {
                    Some(e) => {
                        i = e;
                        // The stars themselves stay quiet.
                        let n = sign.len();
                        out.push((a as u32, (a + n) as u32, K::Mark));
                        out.push(((a + n) as u32, (i - n) as u32, if two { K::Bold } else { K::Italic }));
                        out.push(((i - n) as u32, i as u32, K::Mark));
                    }
                    None => i += sign.len(),
                }
            }
            b'[' => {
                let mid = until(b, i, b"](", false);
                let end = mid.and_then(|m| until(b, m, b")", false));
                match (mid, end) {
                    (Some(m), Some(e)) => {
                        out.push((a as u32, m as u32 - 1, K::Link));
                        out.push((m as u32 - 1, e as u32, K::Soft));
                        i = e;
                    }
                    _ => i += 1,
                }
            }
            b'h' if edge && (s[i..].starts_with("https://") || s[i..].starts_with("http://")) => {
                while i < n && !matches!(b[i], b' ' | b'\t' | b')' | b'>' | b'|' | b'"') {
                    i += 1;
                }
                out.push((a as u32, i as u32, K::Link));
            }
            b'|' if table => {
                i += 1;
                out.push((a as u32, i as u32, K::Mark));
            }
            _ => i += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pieces of some lines as "text:Kind".
    fn read(file: &str, text: &str) -> Vec<String> {
        let id = lang_of(file).unwrap();
        let mut st = St::default();
        let mut out = Vec::new();
        let mut all = Vec::new();
        for l in text.split('\n') {
            st = lex(id, l, st, &mut out);
            let mut last = 0;
            for (a, e, k) in &out {
                assert!(*a >= last && e >= a && *e as usize <= l.len(), "pieces are in order: {out:?} in {l:?}");
                last = *e;
                all.push(format!("{}:{k:?}", &l[*a as usize..*e as usize]));
            }
        }
        all
    }

    #[test]
    fn code_words_strings_and_comments() {
        assert_eq!(read("a.ts", "const x = foo(\"a // b\"); // end"), ["const:Kw", "foo:Call", "\"a // b\":Str", "// end:Comment"]);
        // A comment, a template and a Rust string go on over lines.
        assert_eq!(read("a.ts", "/* one\ntwo */ let y = 1"), ["/*:Comment", " one:Comment", "two */:Comment", "let:Kw", "1:Num"]);
        assert_eq!(read("a.ts", "`a ${b + `c`} d`"), ["`:Str", "a ${:Str", "`:Str", "c`:Str", "}:Str", " d`:Str"]);
        assert_eq!(read("a.rs", "let s = r#\"a \"b\nc\"#; 'x' &'a str"), ["let:Kw", "r#\":Str", "a \"b:Str", "c\"#:Str", "'x':Str", "str:Kw"]);
        // A regex is not a comment; a division is not a regex.
        assert_eq!(read("a.js", "x.split(/\\/[/]/g) + a / b"), ["split:Call", "/\\/[/]/g:Str"]);
        assert_eq!(read("a.py", "def f(): # hi\n    \"\"\"doc\n    more\"\"\""), ["def:Kw", "f:Call", "# hi:Comment", "\"\"\":Str", "doc:Str", "    more\"\"\":Str"]);
    }

    #[test]
    fn jsx_text_and_tags() {
        assert_eq!(read("a.tsx", "<Button size=\"sm\">don't</Button>"), ["<Button:Tag", "size:Key", "\"sm\":Str", "</Button:Tag"]);
        assert_eq!(read("a.tsx", "const a: Array<string> = b < c"), ["const:Kw", "Array:Type", "string:Kw"]);
    }

    #[test]
    fn config_files() {
        assert_eq!(read("a.json", "{\"a\": \"b\", \"n\": 1}"), ["\"a\":Key", "\"b\":Str", "\"n\":Key", "1:Num"]);
        assert_eq!(read("a.yml", "on-push: http://x # why"), ["on-push:Key", "# why:Comment"]);
        assert_eq!(read(".env.local", "KEY=va#lue"), ["KEY:Key"]);
        assert_eq!(read("Cargo.toml", "[deps]\nserde = \"1\""), ["[deps]:Tag", "serde:Key", "\"1\":Str"]);
        assert_eq!(read("a.css", ".btn { color: #fff; }"), [".btn:Type", "color:Key", "#fff:Num"]);
        assert_eq!(read("a.css", "  color: var(--ink);"), ["color:Key", "var:Call", "--ink:Type"]);
    }

    #[test]
    fn html_with_a_script_inside() {
        assert_eq!(
            read("a.html", "<!-- hi\n--><script src=\"a\">let a = 1\n</script><b>x</b>"),
            ["<!-- hi:Comment", "-->:Comment", "<script:Tag", "src:Key", "\"a\":Str", ">:Tag", "let:Kw", "1:Num", "</script:Tag", ">:Tag", "<b:Tag", ">:Tag", "</b:Tag", ">:Tag"]
        );
    }

    #[test]
    fn markdown_and_its_code_blocks() {
        assert_eq!(read("a.md", "## Title"), ["##:Mark", " Title:Head"]);
        assert_eq!(read("a.md", "- [x] a **b** `c*d*` [e](f)"), ["- [x] :Soft", "**:Mark", "b:Bold", "**:Mark", "`:Mark", "c*d*:Code", "`:Mark", "[e]:Link", "(f):Soft"]);
        assert_eq!(read("a.md", "snake_case_name and 2 * 3 * 4"), Vec::<String>::new());
        assert_eq!(read("a.md", "```ts\nlet a\n```\nlet a"), ["```ts:Soft", "let:Kw", "```:Mark"]);
        assert_eq!(read("a.md", "---"), ["---:Mark"]);
        assert_eq!(read("a.md", "| a | b |\n|---|:-:|"), ["|:Mark", "|:Mark", "|:Mark", "|---|:-:|:Mark"]);
        assert_eq!(read("a.md", "``a`b`` x"), ["``:Mark", "a`b:Code", "``:Mark"]);
    }

    #[test]
    fn knows_files_by_name() {
        assert_eq!(lang_of("C:\\x\\Dockerfile.dev").map(lang_name), Some("Dockerfile"));
        assert_eq!(lang_of("Makefile").map(lang_name), Some("Makefile"));
        assert_eq!(lang_of("notes.txt"), None);
        assert!(is_markdown(lang_of("README.md")));
    }

    /// Odd input must not panic (a crash here would close Grace).
    #[test]
    fn survives_anything() {
        let bits = ["\"", "'", "`", "\\", "/*", "*/", "${", "}", "<", "</", ">", "<!--", "-->", "é", "日", "🙂", "r#", "#", "$", "[", "](", ")", "**", "_", "```", "\t", "a", "1", " ", "--", "=", ":", "<script>", "|"];
        let mut seed = 7u64;
        let mut out = Vec::new();
        for id in 0..langs().len() as u8 {
            let mut st = St::default();
            for _ in 0..3000 {
                let mut l = String::new();
                for _ in 0..(seed % 9) {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    l.push_str(bits[(seed >> 33) as usize % bits.len()]);
                }
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 1;
                st = lex(id, &l, st, &mut out);
                let mut last = 0;
                for (a, e, _) in &out {
                    assert!(*a >= last && e >= a && l.is_char_boundary(*a as usize) && l.is_char_boundary(*e as usize), "{l:?} {out:?}");
                    last = *e;
                }
            }
        }
    }
}
