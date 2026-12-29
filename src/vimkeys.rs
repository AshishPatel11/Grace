//! Vim keys: what each key does, and your own changes to that.
//!
//! In config.toml, `vim = true` switches them on. The table `[vim_keys]` changes them, with Vim's
//! own way to write keys:
//!
//! ```toml
//! [vim_keys]
//! half_down = "<C-d>"
//! next_tab = ["gt", "<C-n>"]   # two ways
//! repeat = ""                  # no key
//! ```
//!
//! What is not in the table keeps the key that Vim has. Typing is split into keys here, `Parser`
//! puts them together to commands ("3dw"), and vim.rs and vimbox.rs do them.

use std::fmt::Write;

use crate::input::*;

// ---------------- one key ----------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum K {
    /// A letter or a sign, as it was typed (with Shift).
    Char(char),
    /// Any other key, by Windows' number.
    Named(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub k: K,
    pub ctrl: bool,
    pub alt: bool,
    /// Only for keys that are no letter, and for letters with Ctrl.
    pub shift: bool,
}

/// Vim's names, and what stands on the key.
const NAMES: [(&str, u16, &str); 27] = [
    ("Esc", VK_ESCAPE, "Esc"),
    ("CR", VK_RETURN, "Enter"),
    ("Tab", VK_TAB, "Tab"),
    ("BS", VK_BACK, "Backspace"),
    ("Del", VK_DELETE, "Delete"),
    ("Insert", VK_INSERT, "Insert"),
    ("Up", VK_UP, "↑"),
    ("Down", VK_DOWN, "↓"),
    ("Left", VK_LEFT, "←"),
    ("Right", VK_RIGHT, "→"),
    ("Home", VK_HOME, "Home"),
    ("End", VK_END, "End"),
    ("PageUp", VK_PRIOR, "PgUp"),
    ("PageDown", VK_NEXT, "PgDn"),
    ("F1", 0x70, "F1"),
    ("F2", 0x71, "F2"),
    ("F3", 0x72, "F3"),
    ("F4", 0x73, "F4"),
    ("F5", 0x74, "F5"),
    ("F6", 0x75, "F6"),
    ("F7", 0x76, "F7"),
    ("F8", 0x77, "F8"),
    ("F9", 0x78, "F9"),
    ("F10", 0x79, "F10"),
    ("F11", 0x7A, "F11"),
    ("F12", 0x7B, "F12"),
    ("Enter", VK_RETURN, "Enter"),
];
/// Signs that need a name inside "<...>", and Space.
const SIGNS: [(&str, char); 5] = [("Space", ' '), ("lt", '<'), ("gt", '>'), ("Bar", '|'), ("Bslash", '\\')];

impl Key {
    pub fn char(c: char) -> Key {
        Key { k: K::Char(c), ctrl: false, alt: false, shift: false }
    }

    pub fn named(vk: u16, ctrl: bool, shift: bool, alt: bool) -> Key {
        Key { k: K::Named(vk), ctrl, alt, shift }
    }

    /// A letter or a sign with Ctrl or Alt.
    pub fn with(c: char, ctrl: bool, shift: bool, alt: bool) -> Key {
        Key { k: K::Char(c.to_ascii_lowercase()), ctrl, alt, shift }
    }

    /// The key Windows reports before it knows which letter it makes. None: wait for the letter.
    pub fn pressed(vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<Key> {
        if NAMES.iter().any(|n| n.1 == vk) {
            return Some(Key::named(vk, ctrl, shift, alt));
        }
        // AltGr is Ctrl+Alt: it makes letters.
        if ctrl == alt {
            return None;
        }
        let c = match vk {
            VK_SPACE => ' ',
            _ => key_letter(vk)?,
        };
        Some(Key::with(c, ctrl, shift, alt))
    }

    fn write(self, out: &mut String) {
        let mods = [(self.ctrl, "C-"), (self.shift, "S-"), (self.alt, "A-")];
        let mods: String = mods.iter().filter(|m| m.0).map(|m| m.1).collect();
        let name = match self.k {
            K::Named(vk) => NAMES.iter().find(|n| n.1 == vk).map_or("Esc", |n| n.0).to_string(),
            K::Char(c) => match SIGNS.iter().find(|s| s.1 == c) {
                Some(s) => s.0.to_string(),
                None if mods.is_empty() => {
                    out.push(c);
                    return;
                }
                None => c.to_string(),
            },
        };
        let _ = write!(out, "<{mods}{name}>");
    }

    /// The words on a drawn key.
    fn cap(self) -> String {
        let mut o = String::new();
        for (on, t) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
            if on {
                o.push_str(t);
            }
        }
        match self.k {
            K::Named(vk) => o.push_str(NAMES.iter().find(|n| n.1 == vk).map_or("", |n| n.2)),
            K::Char(' ') => o.push_str("Space"),
            K::Char(c) if self.ctrl || self.alt => o.extend(c.to_uppercase()),
            K::Char(c) => o.push(c),
        }
        o
    }
}

/// "<C-w>h" as keys. Err says what is wrong with it.
pub fn parse(text: &str) -> Result<Vec<Key>, String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let inside = rest.strip_prefix('<').and_then(|r| r.split_once('>')).filter(|(n, _)| !n.is_empty() && !n.contains([' ', '<']));
        let Some((name, after)) = inside else {
            if c.is_control() {
                return Err("a sign that no key makes".into());
            }
            out.push(Key::char(c));
            rest = &rest[c.len_utf8()..];
            continue;
        };
        out.push(one(name).ok_or(format!("<{name}> is not a key"))?);
        rest = after;
    }
    if out.len() > 6 {
        return Err("more than 6 keys".into());
    }
    Ok(out)
}

/// What stands between "<" and ">".
fn one(name: &str) -> Option<Key> {
    let (mut ctrl, mut shift, mut alt, mut n) = (false, false, false, name);
    while n.len() > 2 && n.as_bytes()[1] == b'-' {
        match n.as_bytes()[0].to_ascii_lowercase() {
            b'c' => ctrl = true,
            b's' => shift = true,
            b'a' | b'm' => alt = true,
            _ => return None,
        }
        n = &n[2..];
    }
    if let Some(x) = NAMES.iter().find(|x| x.0.eq_ignore_ascii_case(n)) {
        return Some(Key::named(x.1, ctrl, shift, alt));
    }
    let c = match SIGNS.iter().find(|s| s.0.eq_ignore_ascii_case(n)) {
        Some(s) => s.1,
        None => Some(n.chars().next()?).filter(|c| n.chars().count() == 1 && (ctrl || alt || shift) && !c.is_control())?,
    };
    // "<S-g>" is simply "G".
    Some(if ctrl || alt { Key::with(c, ctrl, shift || c.is_ascii_uppercase() && alt && !ctrl, alt) } else { Key::char(if shift { c.to_ascii_uppercase() } else { c }) })
}

pub fn text_of(keys: &[Key]) -> String {
    let mut o = String::new();
    keys.iter().for_each(|k| k.write(&mut o));
    o
}

/// The words on the drawn keys. Letters that belong together ("gg", "gt") are one.
pub fn caps(keys: &[Key]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut plain = false;
    for k in keys {
        let letter = matches!(k.k, K::Char(c) if c != ' ') && !k.ctrl && !k.alt;
        match out.last_mut().filter(|_| letter && plain) {
            Some(l) => l.push_str(&k.cap()),
            None => out.push(k.cap()),
        }
        plain = letter;
    }
    out
}

// ---------------- what the keys do ----------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Move,
    Scroll,
    Find,
    Copy,
    Grace,
    Edit,
}

impl Group {
    pub const ALL: [Group; 6] = [Group::Move, Group::Scroll, Group::Find, Group::Copy, Group::Grace, Group::Edit];

    pub fn title(self) -> &'static str {
        match self {
            Group::Move => "Move",
            Group::Scroll => "Scroll",
            Group::Find => "Find",
            Group::Copy => "Select, copy, paste",
            Group::Grace => "Grace",
            Group::Edit => "Edit in Rich input",
        }
    }
}

macro_rules! acts {
    ($($act:ident $name:literal $group:ident $words:literal [$($key:literal)*],)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Act { $($act),* }

        /// Every action: its name in config.toml, its place in the list, what it does, its keys.
        pub const ACTS: &[(Act, &str, Group, &str, &[&str])] = &[$((Act::$act, $name, Group::$group, $words, &[$($key),*])),*];
    };
}

acts! {
    Left "left" Move "Left" ["h" "<Left>" "<BS>"],
    Down "down" Move "Down" ["j" "<Down>"],
    Up "up" Move "Up" ["k" "<Up>"],
    Right "right" Move "Right" ["l" "<Right>"],
    Word "word" Move "Next word" ["w"],
    WordEnd "word_end" Move "End of the word" ["e"],
    WordBack "word_back" Move "Word before" ["b"],
    BigWord "big_word" Move "Next word, up to a space" ["W"],
    BigWordEnd "big_word_end" Move "End of it, up to a space" ["E"],
    BigWordBack "big_word_back" Move "Word before, up to a space" ["B"],
    LineStart "line_start" Move "Start of the line" ["0" "<Home>"],
    LineText "line_text" Move "First letter of the line" ["^"],
    LineEnd "line_end" Move "End of the line" ["$" "<End>"],
    Top "top" Move "First line, or line 12 with 12gg" ["gg"],
    Bottom "bottom" Move "Last line" ["G"],
    ParagraphBack "paragraph_back" Move "Empty line above" ["{"],
    Paragraph "paragraph" Move "Empty line below" ["}"],
    Bracket "bracket" Move "The other bracket" ["%"],
    ScreenTop "screen_top" Move "Top of the screen" ["H"],
    ScreenMiddle "screen_middle" Move "Middle of the screen" ["M"],
    ScreenBottom "screen_bottom" Move "Bottom of the screen" ["L"],

    HalfDown "half_down" Scroll "Half a page down" ["<C-d>"],
    HalfUp "half_up" Scroll "Half a page up" ["<C-u>"],
    PageDown "page_down" Scroll "A page down" ["<C-f>" "<PageDown>"],
    PageUp "page_up" Scroll "A page up" ["<C-b>" "<PageUp>"],
    LineDown "scroll_down" Scroll "One line down" ["<C-e>"],
    LineUp "scroll_up" Scroll "One line up" ["<C-y>"],
    Center "center" Scroll "This line to the middle" ["zz"],
    NextChange "next_change" Scroll "Next change in a file" ["]c"],
    PrevChange "previous_change" Scroll "Change before" ["[c"],

    FindChar "find_char" Find "To a letter in this line" ["f"],
    FindCharBack "find_char_back" Find "The same, to the left" ["F"],
    TillChar "till_char" Find "Until just before a letter" ["t"],
    TillCharBack "till_char_back" Find "The same, to the left" ["T"],
    FindAgain "find_again" Find "That letter again" [";"],
    FindOpposite "find_opposite" Find "Again, the other way" [","],
    Search "search" Find "Find a word" ["/" "?"],
    SearchNext "search_next" Find "Next one" ["n"],
    SearchPrev "search_previous" Find "The one before" ["N"],
    SearchWord "search_word" Find "Find the word under the cursor" ["*"],
    LineNumber "line_number" Find "Go to a line of a file" [":"],

    Select "select" Copy "Select" ["v"],
    SelectLines "select_lines" Copy "Select whole lines" ["V"],
    Yank "copy" Copy "Copy: a selection, or with a move (yiw, yy)" ["y"],
    YankLine "copy_line" Copy "Copy the line" ["Y"],
    Paste "paste" Copy "Paste" ["p"],
    PasteBefore "paste_before" Copy "Paste before the cursor" ["P"],

    Normal "normal_mode" Grace "Read with Vim keys, or type again" ["<C-S-x>"],
    Help "help" Grace "This list" ["g?"],
    PaneLeft "pane_left" Grace "Pane on the left" ["<C-w>h" "<C-w><Left>"],
    PaneDown "pane_down" Grace "Pane below" ["<C-w>j" "<C-w><Down>"],
    PaneUp "pane_up" Grace "Pane above" ["<C-w>k" "<C-w><Up>"],
    PaneRight "pane_right" Grace "Pane on the right" ["<C-w>l" "<C-w><Right>"],
    PaneNext "pane_next" Grace "Next pane" ["<C-w>w" "<C-w><C-w>"],
    SplitRight "split_right" Grace "Split right" ["<C-w>v"],
    SplitDown "split_down" Grace "Split down" ["<C-w>s"],
    PaneZoom "pane_zoom" Grace "This pane alone, and back" ["<C-w>o"],
    PaneClose "pane_close" Grace "Close the pane or file" ["<C-w>q" "<C-w>c"],
    TabNew "new_tab" Grace "New tab" ["<C-w>n"],
    TabNext "next_tab" Grace "Next tab, or tab 3 with 3gt" ["gt"],
    TabPrev "previous_tab" Grace "Tab before" ["gT"],
    ProjectNext "next_project" Grace "Next project" ["]p"],
    ProjectPrev "previous_project" Grace "Project before" ["[p"],
    NeedsYou "needs_you" Grace "Chat that needs you" ["gn"],
    FindFile "find_file" Grace "Open a file" ["<Space>f"],
    FindChat "find_chat" Grace "Find an old chat" ["<Space>c"],
    Changes "changes" Grace "What Claude changed" ["<Space>g"],
    Sidebar "sidebar" Grace "Project sidebar" ["<Space>b"],
    RichInput "rich_input" Grace "Open or close Rich input" ["<Space>i"],

    LeaveInsert "leave_insert" Edit "Stop typing (also jk or jj, if you like)" ["<Esc>"],
    Insert "insert" Edit "Type here" ["i" "<Insert>"],
    InsertStart "insert_start" Edit "Type at the start of the line" ["I"],
    Append "append" Edit "Type after the cursor" ["a"],
    AppendEnd "append_end" Edit "Type at the end of the line" ["A"],
    OpenBelow "open_below" Edit "New line below" ["o"],
    OpenAbove "open_above" Edit "New line above" ["O"],
    Delete "delete" Edit "Delete: a selection, or with a move (dw, dd)" ["d"],
    DeleteEnd "delete_to_end" Edit "Delete to the end of the line" ["D"],
    Change "change" Edit "Delete and type (ciw, cc)" ["c"],
    ChangeEnd "change_to_end" Edit "The same, to the end of the line" ["C"],
    DeleteChar "delete_char" Edit "Delete the letter" ["x" "<Del>"],
    DeleteBefore "delete_before" Edit "Delete the letter before" ["X"],
    Substitute "substitute" Edit "Delete the letter and type" ["s"],
    SubstituteLine "substitute_line" Edit "Empty the line and type" ["S"],
    Replace "replace" Edit "Another letter here" ["r"],
    SwapCase "swap_case" Edit "Small to capital, and back" ["~"],
    Join "join" Edit "Put the next line behind this one" ["J"],
    Undo "undo" Edit "Undo" ["u"],
    Redo "redo" Edit "Redo" ["<C-r>"],
    Repeat "repeat" Edit "The last change again" ["."],
}

impl Act {
    pub fn name(self) -> &'static str {
        ACTS[self as usize].1
    }

    pub fn words(self) -> &'static str {
        ACTS[self as usize].3
    }

    /// Waits for a move: "d" + "w".
    fn operator(self) -> bool {
        matches!(self, Act::Delete | Act::Change | Act::Yank)
    }

    /// Waits for a letter: "f" + "x".
    fn takes_char(self) -> bool {
        matches!(self, Act::FindChar | Act::FindCharBack | Act::TillChar | Act::TillCharBack | Act::Replace)
    }
}

/// Which keys do what now.
#[derive(Default)]
pub struct Map {
    keys: Vec<(Vec<Key>, Act)>,
    /// What is wrong in `[vim_keys]`, in words.
    pub problems: Vec<String>,
}

#[derive(Debug, PartialEq)]
enum Found {
    Nothing,
    /// The first keys of something longer.
    More,
    Act(Act),
}

impl Map {
    pub fn new(own: &toml::Table) -> Map {
        let mut m = Map::default();
        for (name, _) in own {
            if !ACTS.iter().any(|a| a.1 == name) {
                m.problems.push(format!("“{name}” is not an action"));
            }
        }
        // Your own keys first: a key of Vim's that you gave to something else is taken.
        for mine in [true, false] {
            for (act, name, _, _, keys) in ACTS {
                let list: Vec<&str> = match own.get(*name) {
                    Some(toml::Value::String(s)) if mine => vec![s],
                    Some(toml::Value::Array(a)) if mine => a.iter().filter_map(|v| v.as_str()).collect(),
                    Some(toml::Value::String(_) | toml::Value::Array(_)) => continue,
                    Some(_) if mine => {
                        m.problems.push(format!("{name}: write the keys in quotes"));
                        continue;
                    }
                    _ if mine => continue,
                    _ => keys.to_vec(),
                };
                for text in list.into_iter().filter(|t| !t.is_empty()) {
                    match parse(text) {
                        Err(e) => m.problems.push(format!("{name}: {e}")),
                        Ok(k) => m.add(k, *act, mine),
                    }
                }
            }
        }
        m
    }

    fn add(&mut self, k: Vec<Key>, act: Act, mine: bool) {
        if let Some((_, old)) = self.keys.iter().find(|x| x.0 == k) {
            if mine && *old != act {
                self.problems.push(format!("{} is there twice: for {} and {}", text_of(&k), old.name(), act.name()));
            }
            return;
        }
        self.keys.push((k, act));
    }

    pub fn of(&self, act: Act) -> impl Iterator<Item = &[Key]> {
        self.keys.iter().filter(move |x| x.1 == act).map(|x| x.0.as_slice())
    }

    pub fn who(&self, keys: &[Key]) -> Option<Act> {
        self.keys.iter().find(|x| x.0 == keys).map(|x| x.1)
    }

    fn find(&self, typed: &[Key]) -> Found {
        // The short one wins at once: there is no waiting time to choose a longer one.
        if let Some(a) = self.who(typed) {
            return Found::Act(a);
        }
        if self.keys.iter().any(|x| x.0.starts_with(typed)) { Found::More } else { Found::Nothing }
    }

    /// The shortcut that starts and ends reading: it must work while you type, so the first key
    /// counts only with Ctrl or Alt, or when it is no letter.
    pub fn normal(&self, key: Key) -> bool {
        (key.ctrl || key.alt || matches!(key.k, K::Named(_))) && self.who(&[key]) == Some(Act::Normal)
    }

    /// The pairs of letters that end typing, for Claude's own line.
    pub fn typing_ends(&self) -> Vec<String> {
        let plain = |k: &Key| matches!(k.k, K::Char(c) if c != ' ') && !k.ctrl && !k.alt;
        self.of(Act::LeaveInsert).filter(|k| k.len() == 2 && k.iter().all(plain)).map(text_of).collect()
    }

    /// Two letters that end typing, like "jk".
    pub fn ends_typing(&self, a: char, b: char) -> bool {
        self.who(&[Key::char(a), Key::char(b)]) == Some(Act::LeaveInsert)
    }
}

// ---------------- commands ----------------

/// Something to do: "3dw" is Word, 3 times, for Delete.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cmd {
    pub act: Act,
    pub count: Option<usize>,
    pub op: Option<Act>,
    pub arg: Arg,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arg {
    None,
    /// The letter after f, t, r.
    Char(char),
    /// "iw", "a(": everything around it too, and which.
    Object(bool, char),
    /// "dd", "yy": the whole line.
    Line,
}

#[derive(Debug, PartialEq)]
pub enum Step {
    /// Not a command yet.
    Wait,
    /// These keys mean nothing here.
    No,
    Do(Cmd),
}

/// What was typed of a command so far.
#[derive(Default, Debug)]
pub struct Parser {
    typed: Vec<Key>,
    /// Everything since the last command, for the mode sign.
    shown: String,
    count: Option<usize>,
    op: Option<(Act, Option<usize>)>,
    /// The next letter belongs to this.
    wait: Option<Wait>,
}

#[derive(Debug, Clone, Copy)]
enum Wait {
    Char(Act),
    Object(bool),
}

impl Parser {
    /// True when something was typed already.
    pub fn clear(&mut self) -> bool {
        let some = !self.shown.is_empty();
        *self = Parser::default();
        some
    }

    pub fn shown(&self) -> &str {
        &self.shown
    }

    fn done(&mut self, act: Act, arg: Arg) -> Step {
        let count = match (self.op.and_then(|o| o.1), self.count) {
            (None, None) => None,
            (a, b) => Some((a.unwrap_or(1) * b.unwrap_or(1)).min(99_999)),
        };
        let cmd = Cmd { act, count, op: self.op.map(|o| o.0), arg };
        *self = Parser::default();
        Step::Do(cmd)
    }

    /// The next key. `selecting`: something is selected with v or V.
    pub fn key(&mut self, map: &Map, key: Key, selecting: bool) -> Step {
        key.write(&mut self.shown);
        let plain = match key {
            Key { k: K::Char(c), ctrl: false, alt: false, .. } => Some(c),
            Key { k: K::Named(VK_RETURN), .. } => Some('\n'),
            _ => None,
        };
        if let Some(w) = self.wait {
            return match (w, plain) {
                (Wait::Char(a), Some(c)) => self.done(a, Arg::Char(c)),
                (Wait::Object(around), Some(c)) if "wW\"'`()b[]{}B<>p".contains(c) => {
                    let act = if around { Act::Append } else { Act::Insert };
                    self.done(act, Arg::Object(around, c))
                }
                _ => self.no(),
            };
        }
        if let (true, Some(d)) = (self.typed.is_empty(), plain.and_then(|c| c.to_digit(10))) {
            if d != 0 || self.count.is_some() {
                self.count = Some((self.count.unwrap_or(0) * 10 + d as usize).min(99_999));
                return Step::Wait;
            }
        }
        self.typed.push(key);
        let act = match map.find(&self.typed) {
            Found::More => return Step::Wait,
            Found::Nothing => return self.no(),
            Found::Act(a) => a,
        };
        self.typed.clear();
        if (self.op.is_some() || selecting) && matches!(act, Act::Insert | Act::Append) {
            self.wait = Some(Wait::Object(act == Act::Append));
            return Step::Wait;
        }
        if act.takes_char() {
            self.wait = Some(Wait::Char(act));
            return Step::Wait;
        }
        if act.operator() && !selecting {
            return match self.op {
                None => {
                    self.op = Some((act, self.count.take()));
                    Step::Wait
                }
                Some((o, _)) if o == act => self.done(act, Arg::Line),
                _ => self.no(),
            };
        }
        self.done(act, Arg::None)
    }

    fn no(&mut self) -> Step {
        self.clear();
        Step::No
    }
}

// ---------------- config.toml ----------------

/// The settings file with one value changed. Everything else in it stays as you wrote it, your
/// comments too. `table`: "" is the top of the file. None as the value takes the line away.
pub fn change_settings(file: &str, table: &str, name: &str, value: Option<toml_edit::Value>) -> Result<String, String> {
    let (bom, text) = file.strip_prefix('\u{FEFF}').map_or(("", file), |t| ("\u{FEFF}", t));
    let crlf = text.contains("\r\n");
    let mut doc: toml_edit::DocumentMut = text.replace("\r\n", "\n").parse().map_err(|e: toml_edit::TomlError| e.message().to_string())?;
    let at: &mut toml_edit::Table = match table {
        "" => doc.as_table_mut(),
        t => {
            let new = || toml_edit::Item::Table(toml_edit::Table::new());
            doc.entry(t).or_insert_with(new).as_table_mut().ok_or(format!("[{t}] is not a table"))?
        }
    };
    match value {
        None => {
            at.remove(name);
        }
        Some(mut v) => match at.get_mut(name).and_then(|i| i.as_value_mut()) {
            // The comment behind the old value stays.
            Some(old) => {
                *v.decor_mut() = old.decor().clone();
                *old = v;
            }
            None => {
                at.insert(name, toml_edit::Item::Value(v));
            }
        },
    }
    let out = doc.to_string();
    Ok(format!("{bom}{}", if crlf { out.replace('\n', "\r\n") } else { out }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(own: &str) -> Map {
        Map::new(&own.parse().unwrap())
    }

    fn run(m: &Map, keys: &str, selecting: bool) -> Step {
        let mut p = Parser::default();
        let mut last = Step::No;
        let keys = parse(keys).unwrap();
        for (i, k) in keys.iter().enumerate() {
            last = p.key(m, *k, selecting);
            assert!(i + 1 == keys.len() || last == Step::Wait, "{keys:?}: {last:?} after {i}");
        }
        last
    }

    fn cmd(act: Act, count: Option<usize>, op: Option<Act>, arg: Arg) -> Step {
        Step::Do(Cmd { act, count, op, arg })
    }

    #[test]
    fn keys_are_read_and_written() {
        for t in ["gg", "<C-w>h", "<C-S-x>", "<Space>f", "$", "<Esc>", "<A-j>", "<S-Tab>", "<lt>", "<C-Space>", "é", "g?", "<C-]>"] {
            assert_eq!(text_of(&parse(t).unwrap()), t);
        }
        // Other ways to write the same.
        for (a, b) in [("<c-W>H", "<C-w>H"), ("<S-g>", "G"), ("<enter>", "<CR>"), ("<M-x>", "<A-x>"), ("<", "<lt>"), ("a<b", "a<lt>b"), ("<>", "<lt><gt>")] {
            assert_eq!(text_of(&parse(a).unwrap()), b, "{a}");
        }
        for t in ["<C-foo>", "<foo>", "<X-a>", "abcdefg", "\t"] {
            assert!(parse(t).is_err(), "{t}");
        }
        assert_eq!(caps(&parse("<C-w>h").unwrap()), ["Ctrl+W", "h"]);
        assert_eq!(caps(&parse("gg").unwrap()), ["gg"]);
        assert_eq!(caps(&parse("<Space>f").unwrap()), ["Space", "f"]);
    }

    #[test]
    fn the_list_is_whole() {
        let m = map("");
        assert_eq!(m.problems, Vec::<String>::new());
        for (i, (act, name, _, words, keys)) in ACTS.iter().enumerate() {
            assert_eq!(*act as usize, i);
            assert!(ACTS.iter().filter(|a| a.1 == *name).count() == 1 && !words.is_empty(), "{name}");
            // Each key of the list works: no shorter one stands in its way.
            assert_eq!(m.of(*act).count(), keys.len(), "{name}");
            for k in *keys {
                let k = parse(k).unwrap();
                assert!((1..k.len()).all(|n| m.find(&k[..n]) == Found::More), "{name}");
            }
        }
    }

    #[test]
    fn commands() {
        let m = map("");
        assert_eq!(run(&m, "3dw", false), cmd(Act::Word, Some(3), Some(Act::Delete), Arg::None));
        assert_eq!(run(&m, "2d3w", false), cmd(Act::Word, Some(6), Some(Act::Delete), Arg::None));
        assert_eq!(run(&m, "dd", false), cmd(Act::Delete, None, Some(Act::Delete), Arg::Line));
        assert_eq!(run(&m, "ciw", false), cmd(Act::Insert, None, Some(Act::Change), Arg::Object(false, 'w')));
        assert_eq!(run(&m, "ya\"", false), cmd(Act::Append, None, Some(Act::Yank), Arg::Object(true, '"')));
        assert_eq!(run(&m, "dt)", false), cmd(Act::TillChar, None, Some(Act::Delete), Arg::Char(')')));
        assert_eq!(run(&m, "f3", false), cmd(Act::FindChar, None, None, Arg::Char('3')));
        assert_eq!(run(&m, "10gg", false), cmd(Act::Top, Some(10), None, Arg::None));
        assert_eq!(run(&m, "0", false), cmd(Act::LineStart, None, None, Arg::None));
        assert_eq!(run(&m, "i", false), cmd(Act::Insert, None, None, Arg::None));
        assert_eq!(run(&m, "ip", true), cmd(Act::Insert, None, None, Arg::Object(false, 'p')));
        assert_eq!(run(&m, "y", true), cmd(Act::Yank, None, None, Arg::None));
        assert_eq!(run(&m, "<C-w><C-w>", false), cmd(Act::PaneNext, None, None, Arg::None));
        assert_eq!(run(&m, "gz", false), Step::No);
        assert_eq!(run(&m, "dy", false), Step::No);
        assert_eq!(run(&m, "diz", false), Step::No);
    }

    #[test]
    fn your_own_keys() {
        let m = map("down = \"e\"\nword_end = [\"k\", \"<C-e>\"]\nup = \"\"\nleave_insert = [\"<Esc>\", \"jk\"]");
        assert_eq!(m.problems, Vec::<String>::new());
        assert_eq!(run(&m, "e", false), cmd(Act::Down, None, None, Arg::None));
        assert_eq!(run(&m, "k", false), cmd(Act::WordEnd, None, None, Arg::None));
        // <C-e> was "scroll_down": that one has no key now. "up" gave its key away itself.
        assert_eq!((m.of(Act::LineDown).count(), m.of(Act::Up).count(), m.of(Act::Down).count()), (0, 0, 1));
        assert!(m.ends_typing('j', 'k') && !m.ends_typing('j', 'j'));
        // What cannot be right is said, and the rest works.
        let m = map("downn = \"j\"\nup = 3\nleft = \"<C-foo>\"\nword = \"x\"\nword_back = \"x\"");
        assert_eq!(m.problems.len(), 4, "{:?}", m.problems);
        assert_eq!(run(&m, "j", false), cmd(Act::Down, None, None, Arg::None));
    }

    #[test]
    fn the_settings_file_keeps_your_words() {
        let set = |f: &str, t: &str, n: &str, v: &str| change_settings(f, t, n, Some(v.into())).unwrap();
        let file = "# mine\nfont_size = 12.0 # big\r\n\r\n[[profiles]]\nname = \"Claude\"\n".replace("\r\n", "\n");
        let yes = change_settings(&file, "", "vim", Some(true.into())).unwrap();
        assert_eq!(yes, "# mine\nfont_size = 12.0 # big\nvim = true\n\n[[profiles]]\nname = \"Claude\"\n");
        assert!(change_settings(&yes, "", "vim", Some(false.into())).unwrap().contains("vim = false\n"));
        let own = set(&yes, "vim_keys", "down", "e");
        assert!(own.starts_with(&yes[..20]) && own.ends_with("[vim_keys]\ndown = \"e\"\n"), "{own}");
        let own = own.replace("\"e\"", "\"e\" # Colemak");
        assert!(set(&own, "vim_keys", "down", "n").contains("down = \"n\" # Colemak"));
        assert!(!change_settings(&own, "vim_keys", "down", None).unwrap().contains("down"));
        // Windows' line ends and the mark at the start stay.
        assert_eq!(change_settings("\u{FEFF}a = 1\r\n", "", "vim", Some(true.into())).unwrap(), "\u{FEFF}a = 1\r\nvim = true\r\n");
        assert!(change_settings("a = ", "", "vim", Some(true.into())).is_err());
    }
}
