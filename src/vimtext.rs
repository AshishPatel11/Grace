//! Vim's moves over any text: a terminal, an open file, or the Rich input box. A move says where
//! the cursor goes, and how much of the text an operator ("d", "y") takes.
//!
//! A place is (line, column), both counted from 0, in letters. The second half of a wide letter in
//! a terminal is '\0': it belongs to the letter before it.

use std::borrow::Cow;

use crate::vimkeys::{Act, Arg, Cmd};

pub type At = (usize, usize);

pub trait Lines {
    /// At least 1.
    fn count(&self) -> usize;
    /// Without the line end.
    fn line(&self, i: usize) -> Cow<'_, [char]>;
}

/// What an operator takes from the cursor to the end of the move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Take {
    /// Up to the end, without the letter there.
    Until,
    /// With it.
    With,
    /// Whole lines.
    Lines,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Space,
    Word,
    Sign,
}

fn kind(c: char, big: bool) -> Kind {
    if c.is_whitespace() {
        Kind::Space
    } else if big || c.is_alphanumeric() || c == '_' || c == '\0' {
        Kind::Word
    } else {
        Kind::Sign
    }
}

/// The kind of every letter of a line; the second half of a wide one is like the first.
fn kinds(line: &[char], big: bool) -> Vec<Kind> {
    let mut out: Vec<Kind> = Vec::with_capacity(line.len());
    for c in line {
        let k = if *c == '\0' { out.last().copied().unwrap_or(Kind::Word) } else { kind(*c, big) };
        out.push(k);
    }
    out
}

fn blank(line: &[char]) -> bool {
    line.iter().all(|c| c.is_whitespace())
}

/// The first letter of a line that is no space.
pub fn first_letter(line: &[char]) -> usize {
    line.iter().position(|c| !c.is_whitespace()).unwrap_or(line.len().saturating_sub(1))
}

/// The start of the letter at `col`, in a line that can have wide ones.
fn whole(line: &[char], col: usize) -> usize {
    let mut c = col.min(line.len().saturating_sub(1));
    while c > 0 && line[c] == '\0' {
        c -= 1;
    }
    c
}

/// The next letter of the line, or its end.
fn after(line: &[char], col: usize) -> usize {
    let mut c = (col + 1).min(line.len());
    while c < line.len() && line[c] == '\0' {
        c += 1;
    }
    c
}

/// A place to stand on: not behind the last letter.
pub fn stand(t: &dyn Lines, at: At) -> At {
    let l = at.0.min(t.count() - 1);
    (l, whole(&t.line(l), at.1))
}

/// The letter that `f` and its friends went to last: which one, and to where.
pub type LastFind = Option<(Act, char)>;

fn next_word(t: &dyn Lines, at: At, big: bool) -> Option<At> {
    let (mut l, mut c) = at;
    let mut k = kinds(&t.line(l), big);
    if let Some(here) = k.get(c).copied().filter(|k| *k != Kind::Space) {
        while k.get(c) == Some(&here) {
            c += 1;
        }
    }
    loop {
        while k.get(c) == Some(&Kind::Space) {
            c += 1;
        }
        if c < k.len() {
            return Some((l, c));
        }
        if l + 1 >= t.count() {
            return None;
        }
        l += 1;
        c = 0;
        k = kinds(&t.line(l), big);
        if k.is_empty() {
            return Some((l, 0)); // an empty line is a word too
        }
    }
}

fn word_end(t: &dyn Lines, at: At, big: bool) -> Option<At> {
    let (mut l, mut c) = (at.0, at.1 + 1);
    let mut k = kinds(&t.line(l), big);
    loop {
        while k.get(c) == Some(&Kind::Space) {
            c += 1;
        }
        if let Some(here) = k.get(c).copied() {
            while k.get(c + 1) == Some(&here) {
                c += 1;
            }
            return Some((l, c));
        }
        if l + 1 >= t.count() {
            return None;
        }
        l += 1;
        c = 0;
        k = kinds(&t.line(l), big);
    }
}

fn word_back(t: &dyn Lines, at: At, big: bool) -> Option<At> {
    let (mut l, mut c) = at;
    let mut k = kinds(&t.line(l), big);
    c = c.min(k.len());
    loop {
        while c > 0 && k[c - 1] == Kind::Space {
            c -= 1;
        }
        if c > 0 {
            let here = k[c - 1];
            while c > 0 && k[c - 1] == here {
                c -= 1;
            }
            return Some((l, c));
        }
        if l == 0 {
            return None;
        }
        l -= 1;
        k = kinds(&t.line(l), big);
        c = k.len();
        if c == 0 {
            return Some((l, 0));
        }
    }
}

const PAIRS: [(char, char); 4] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')];

/// How far a bracket or a paragraph is looked for: a terminal can hold very many lines.
const FAR: usize = 5000;

/// The bracket that belongs to the one at `at`. `<` and `>` are mostly no brackets.
fn partner(t: &dyn Lines, at: At, open: char, close: char) -> Option<At> {
    let forward = t.line(at.0).get(at.1) == Some(&open);
    let mut deep = 0;
    let mut l = at.0;
    let mut from = Some(at.1);
    for _ in 0..FAR {
        let line = t.line(l);
        let mut c = from.take().unwrap_or(if forward { 0 } else { line.len().saturating_sub(1) });
        while c < line.len() {
            match line[c] {
                x if x == open => deep += if forward { 1 } else { -1 },
                x if x == close => deep += if forward { -1 } else { 1 },
                _ => {}
            }
            if deep == 0 {
                return Some((l, c));
            }
            if !forward && c == 0 {
                break;
            }
            c = if forward { c + 1 } else { c - 1 };
        }
        l = if forward { l + 1 } else { l.checked_sub(1)? };
        if l >= t.count() {
            return None;
        }
    }
    None
}

/// The next empty line (or the one before), or the end of the text.
fn paragraph(t: &dyn Lines, line: usize, forward: bool) -> At {
    let step = |l: usize| if forward { (l + 1 < t.count()).then_some(l + 1) } else { l.checked_sub(1) };
    let mut l = line;
    let mut text = false;
    for _ in 0..FAR {
        let b = blank(&t.line(l));
        if b && text {
            return (l, 0);
        }
        text |= !b;
        match step(l) {
            Some(n) => l = n,
            None => break,
        }
    }
    (l, if forward { t.line(l).len() } else { 0 })
}

fn find_char(line: &[char], from: usize, c: char, act: Act, n: usize, again: bool) -> Option<usize> {
    let till = matches!(act, Act::TillChar | Act::TillCharBack);
    // ";" after "t": not the letter we stand in front of already.
    let skip = if till && again { 1 } else { 0 };
    if matches!(act, Act::FindChar | Act::TillChar) {
        let at = (from + 1 + skip..line.len()).filter(|i| line[*i] == c).nth(n - 1)?;
        Some(if till { whole(line, at - 1) } else { at })
    } else {
        let at = (0..from.saturating_sub(skip)).rev().filter(|i| line[*i] == c).nth(n - 1)?;
        Some(if till { after(line, at) } else { at })
    }
}

/// Where a move goes from `at`. None: it cannot go there, so an operator does nothing. The moves
/// that depend on the screen (up, down, half a page) are not here: each place does its own.
pub fn go(t: &dyn Lines, at: At, act: Act, count: Option<usize>, arg: Arg, last: &mut LastFind) -> Option<(At, Take)> {
    let n = count.unwrap_or(1).max(1);
    let line = t.line(at.0);
    let same = |c: usize, take: Take| Some(((at.0, c), take));
    let repeat = |step: &dyn Fn(At) -> Option<At>| {
        let mut p = at;
        for _ in 0..n.min(FAR) {
            match step(p) {
                Some(q) => p = q,
                None => break,
            }
        }
        p
    };
    // At the end of the text: an operator takes everything up to it.
    let end = || (t.count() - 1, t.line(t.count() - 1).len());
    match act {
        Act::Left => same((0..n).fold(whole(&line, at.1), |c, _| if c == 0 { 0 } else { whole(&line, c - 1) }), Take::Until),
        Act::Right => same((0..n.min(line.len())).fold(at.1, |c, _| after(&line, c)), Take::Until),
        Act::LineStart => same(0, Take::Until),
        Act::LineText => same(first_letter(&line), Take::Until),
        Act::LineEnd => {
            let l = (at.0 + n - 1).min(t.count() - 1);
            let len = t.line(l).len();
            Some(((l, len.saturating_sub(1)), if len == 0 { Take::Until } else { Take::With }))
        }
        Act::Word | Act::BigWord => {
            let big = act == Act::BigWord;
            let mut p = at;
            for _ in 0..n.min(FAR) {
                match next_word(t, p, big) {
                    Some(q) => p = q,
                    None => return Some((end(), Take::Until)),
                }
            }
            Some((p, Take::Until))
        }
        Act::WordEnd | Act::BigWordEnd => Some((repeat(&|p| word_end(t, p, act == Act::BigWordEnd)), Take::With)),
        Act::WordBack | Act::BigWordBack => Some((repeat(&|p| word_back(t, p, act == Act::BigWordBack)), Take::Until)),
        Act::Top | Act::Bottom => {
            let l = count.map_or(if act == Act::Top { 0 } else { t.count() - 1 }, |c| c.max(1).min(t.count()) - 1);
            Some(((l, first_letter(&t.line(l))), Take::Lines))
        }
        Act::Paragraph | Act::ParagraphBack => {
            Some(((0..n.min(FAR)).fold(at, |p, _| paragraph(t, p.0, act == Act::Paragraph)), Take::Until))
        }
        Act::Bracket => {
            // On a bracket, or the next one in this line.
            let c = (at.1..line.len()).find(|c| PAIRS[..3].iter().any(|p| p.0 == line[*c] || p.1 == line[*c]))?;
            let pair = PAIRS.iter().find(|p| p.0 == line[c] || p.1 == line[c])?;
            partner(t, (at.0, c), pair.0, pair.1).map(|p| (p, Take::With))
        }
        Act::FindChar | Act::FindCharBack | Act::TillChar | Act::TillCharBack => {
            let Arg::Char(c) = arg else { return None };
            *last = Some((act, c));
            let to = find_char(&line, at.1, c, act, n, false)?;
            same(to, if matches!(act, Act::FindChar | Act::TillChar) { Take::With } else { Take::Until })
        }
        Act::FindAgain | Act::FindOpposite => {
            let (act2, c) = (*last)?;
            let act2 = match act2 {
                a if act == Act::FindAgain => a,
                Act::FindChar => Act::FindCharBack,
                Act::FindCharBack => Act::FindChar,
                Act::TillChar => Act::TillCharBack,
                _ => Act::TillChar,
            };
            let to = find_char(&line, at.1, c, act2, n, true)?;
            same(to, if matches!(act2, Act::FindChar | Act::TillChar) { Take::With } else { Take::Until })
        }
        _ => None,
    }
}

/// "iw", "a(", "ip": from, up to (not with it), and if it is whole lines.
pub fn object(t: &dyn Lines, at: At, around: bool, what: char, count: usize) -> Option<(At, At, bool)> {
    let line = t.line(at.0);
    match what {
        'w' | 'W' => {
            let k = kinds(&line, what == 'W');
            let c = at.1.min(k.len().checked_sub(1)?);
            let run = |from: usize| (from..k.len()).find(|i| k[*i] != k[from]).unwrap_or(k.len());
            let start = (0..=c).rev().find(|i| *i == 0 || k[*i - 1] != k[c])?;
            let mut e = run(c);
            for _ in 1..count {
                e = if e < k.len() { run(e) } else { e };
            }
            if !around {
                return Some(((at.0, start), (at.0, e), false));
            }
            // With the spaces behind it, or without any: the ones before it.
            let more = |e: usize| if e < k.len() && (k[e] == Kind::Space) != (k[c] == Kind::Space) { run(e) } else { e };
            let with = more(e);
            let start = if with == e && k[c] != Kind::Space { (0..start).rev().find(|i| k[*i] != Kind::Space).map_or(if start > 0 { 0 } else { start }, |i| i + 1) } else { start };
            Some(((at.0, start), (at.0, with), false))
        }
        '"' | '\'' | '`' => {
            // Pairs count from the start of the line; a sign after a backslash is no quote.
            let marks: Vec<usize> = (0..line.len()).filter(|i| line[*i] == what && !(*i > 0 && line[*i - 1] == '\\')).collect();
            let pair = marks.chunks_exact(2).find(|p| at.1 <= p[1])?;
            let (a, e) = (pair[0], pair[1]);
            if !around {
                return Some(((at.0, a + 1), (at.0, e), false));
            }
            let e = (e + 1..line.len()).find(|i| !line[*i].is_whitespace()).unwrap_or(line.len());
            Some(((at.0, a), (at.0, e), false))
        }
        'p' => {
            let b = blank(&line);
            let mut from = at.0;
            while from > 0 && at.0 - from < FAR && blank(&t.line(from - 1)) == b {
                from -= 1;
            }
            let run = |mut l: usize| {
                let b = blank(&t.line(l));
                while l + 1 < t.count() && l - at.0 < FAR && blank(&t.line(l + 1)) == b {
                    l += 1;
                }
                l
            };
            let mut to = run(at.0);
            if around && to + 1 < t.count() {
                to = run(to + 1);
            } else if around {
                while from > 0 && blank(&t.line(from - 1)) != b {
                    from -= 1;
                }
            }
            Some(((from, 0), (to, t.line(to).len()), true))
        }
        c => {
            let (open, close) = match c {
                'b' => ('(', ')'),
                'B' => ('{', '}'),
                c => *PAIRS.iter().find(|p| p.0 == c || p.1 == c)?,
            };
            let mut a = around_of(t, at, open, close)?;
            for _ in 1..count {
                let before = if a.1 > 0 { (a.0, a.1 - 1) } else { (a.0.checked_sub(1)?, usize::MAX) };
                a = outside(t, before, open, close)?;
            }
            let e = partner(t, a, open, close)?;
            if around {
                return Some((a, (e.0, e.1 + 1), false));
            }
            // "{" at the end of its line and "}" alone in its line: the lines between them.
            let inside = (a.0, a.1 + 1);
            if e.0 > a.0 + 1 && t.line(a.0).len() == inside.1 && blank(&t.line(e.0)[..e.1]) {
                return Some(((a.0 + 1, 0), (e.0 - 1, t.line(e.0 - 1).len()), true));
            }
            Some((inside, e, false))
        }
    }
}

/// The open bracket around `at`, or the one at it, or the next one in the line.
fn around_of(t: &dyn Lines, at: At, open: char, close: char) -> Option<At> {
    let line = t.line(at.0);
    match line.get(at.1) {
        Some(c) if *c == open => return Some(at),
        Some(c) if *c == close => return partner(t, at, open, close),
        _ => {}
    }
    outside(t, at, open, close).or_else(|| (at.1..line.len()).find(|c| line[*c] == open).map(|c| (at.0, c)))
}

fn outside(t: &dyn Lines, at: At, open: char, close: char) -> Option<At> {
    let mut deep = 0;
    let (mut l, mut c) = at;
    for _ in 0..FAR {
        let line = t.line(l);
        let upto = c.saturating_add(1).min(line.len());
        for i in (0..upto).rev() {
            if line[i] == close {
                deep += 1;
            } else if line[i] == open {
                if deep == 0 {
                    return Some((l, i));
                }
                deep -= 1;
            }
        }
        l = l.checked_sub(1)?;
        c = usize::MAX;
    }
    None
}

/// From, up to (not with it), and if it is whole lines.
pub type Range = (At, At, bool);

/// The text that an operator takes: "dw", "yi(", "cc".
pub fn range(t: &dyn Lines, at: At, cmd: Cmd, last: &mut LastFind) -> Option<Range> {
    let n = cmd.count.unwrap_or(1).max(1);
    let end = t.count() - 1;
    let whole = |a: usize, e: usize| Some(((a, 0), (e, t.line(e).len()), true));
    match (cmd.act, cmd.arg) {
        (_, Arg::Line) => return if n > 1 && at.0 == end { None } else { whole(at.0, (at.0 + n - 1).min(end)) },
        (_, Arg::Object(around, c)) => return object(t, at, around, c, n),
        (Act::Down, _) => return if at.0 == end { None } else { whole(at.0, (at.0 + n).min(end)) },
        (Act::Up, _) => return if at.0 == 0 { None } else { whole(at.0.saturating_sub(n), at.0) },
        _ => {}
    }
    // "cw" on a word stops at its end, like "ce" but never in the next word.
    let words = matches!(cmd.act, Act::Word | Act::BigWord);
    if cmd.op == Some(Act::Change) && words && t.line(at.0).get(at.1).is_some_and(|c| !c.is_whitespace()) {
        let (what, to_end) = if cmd.act == Act::Word { ('w', Act::WordEnd) } else { ('W', Act::BigWordEnd) };
        let (_, mut e, _) = object(t, at, false, what, 1)?;
        if n > 1 {
            e = go(t, (e.0, e.1 - 1), to_end, Some(n - 1), Arg::None, &mut None)?.0;
            e.1 += 1;
        }
        return Some((at, e, false));
    }
    let (to, take) = go(t, at, cmd.act, cmd.count, cmd.arg, last)?;
    if take == Take::Lines {
        return whole(at.0.min(to.0), at.0.max(to.0));
    }
    let (a, mut e) = (at.min(to), at.max(to));
    if take == Take::With {
        e.1 = (e.1 + 1).min(t.line(e.0).len());
    } else if e.0 > a.0 && e.1 <= t.line(e.0).iter().position(|c| !c.is_whitespace()).unwrap_or(0) && to > at {
        // Up to the start of a later line: the line before it ends it.
        let mut l = e.0 - 1;
        while l > a.0 && t.line(l).is_empty() && words {
            l -= 1;
        }
        e = (l, t.line(l).len());
        if cmd.act == Act::Paragraph && a.1 == 0 {
            return whole(a.0, e.0);
        }
    }
    (a < e || cmd.op == Some(Act::Change)).then_some((a, e, false))
}

/// The word under the cursor, or the next one in the line: for "*".
pub fn word_here(t: &dyn Lines, at: At) -> Option<String> {
    let line = t.line(at.0);
    let k = kinds(&line, false);
    let c = (at.1..k.len()).find(|c| k[*c] == Kind::Word)?;
    let a = (0..=c).rev().find(|i| *i == 0 || k[*i - 1] != Kind::Word)?;
    let e = (c..k.len()).find(|i| k[*i] != Kind::Word).unwrap_or(k.len());
    Some(line[a..e].iter().filter(|c| **c != '\0').collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    pub struct Text(pub Vec<Vec<char>>);

    impl Lines for Text {
        fn count(&self) -> usize {
            self.0.len()
        }
        fn line(&self, i: usize) -> Cow<'_, [char]> {
            Cow::Borrowed(&self.0[i])
        }
    }

    fn text(s: &str) -> Text {
        Text(s.split('\n').map(|l| l.chars().collect()).collect())
    }

    fn to(s: &str, at: At, act: Act, n: usize) -> At {
        go(&text(s), at, act, Some(n), Arg::None, &mut None).unwrap().0
    }

    #[test]
    fn words() {
        let s = "let x = foo(bar);\n\n  end";
        assert_eq!(to(s, (0, 0), Act::Word, 1), (0, 4));
        assert_eq!(to(s, (0, 8), Act::Word, 1), (0, 11), "a sign is its own word");
        assert_eq!(to(s, (0, 8), Act::BigWord, 1), (1, 0), "an empty line is a word");
        assert_eq!(to(s, (1, 0), Act::Word, 1), (2, 2));
        assert_eq!(to(s, (2, 2), Act::Word, 1), (2, 5), "the end of the text");
        assert_eq!(to(s, (0, 0), Act::WordEnd, 1), (0, 2));
        assert_eq!(to(s, (0, 2), Act::WordEnd, 2), (0, 6));
        assert_eq!(to(s, (0, 15), Act::WordEnd, 2), (2, 4));
        assert_eq!(to(s, (2, 2), Act::WordBack, 1), (1, 0));
        assert_eq!(to(s, (1, 0), Act::WordBack, 1), (0, 15));
        assert_eq!(to(s, (0, 9), Act::WordBack, 2), (0, 6));
        assert_eq!(to(s, (0, 0), Act::WordBack, 3), (0, 0));
    }

    #[test]
    fn lines_and_paragraphs() {
        let s = "one\n two\n\n\nthree\nfour";
        assert_eq!(to(s, (1, 2), Act::LineStart, 1), (1, 0));
        assert_eq!(to(s, (1, 3), Act::LineText, 1), (1, 1));
        assert_eq!(to(s, (0, 0), Act::LineEnd, 2), (1, 3));
        assert_eq!(to(s, (0, 1), Act::Paragraph, 1), (2, 0));
        assert_eq!(to(s, (2, 0), Act::Paragraph, 1), (5, 4));
        assert_eq!(to(s, (5, 0), Act::ParagraphBack, 1), (3, 0));
        assert_eq!(to(s, (3, 0), Act::ParagraphBack, 1), (0, 0));
        assert_eq!(to(s, (0, 0), Act::Bottom, 5), (4, 0));
        assert_eq!(go(&text(s), (0, 0), Act::Bottom, None, Arg::None, &mut None), Some(((5, 0), Take::Lines)));
    }

    #[test]
    fn letters_in_the_line() {
        let t = text("a.b.c.d");
        let mut last = None;
        let mut f = |at: usize, act, n| go(&t, (0, at), act, Some(n), Arg::Char('.'), &mut last).map(|r| r.0 .1);
        assert_eq!((f(0, Act::FindChar, 1), f(0, Act::FindChar, 3), f(0, Act::FindChar, 4)), (Some(1), Some(5), None));
        assert_eq!((f(6, Act::FindCharBack, 1), f(6, Act::TillCharBack, 1)), (Some(5), Some(6)));
        assert_eq!(f(0, Act::TillChar, 1), Some(0));
        let mut again = |at: usize, act| go(&t, (0, at), act, None, Arg::None, &mut last).map(|r| r.0 .1);
        assert_eq!(again(0, Act::FindAgain), Some(2), "not the one it stands in front of");
        assert_eq!(again(6, Act::FindOpposite), Some(4));
    }

    #[test]
    fn brackets() {
        let s = "f(a, g(b), [c]) {\n  x();\n}";
        assert_eq!(to(s, (0, 1), Act::Bracket, 1), (0, 14));
        assert_eq!(to(s, (0, 14), Act::Bracket, 1), (0, 1));
        assert_eq!(to(s, (0, 15), Act::Bracket, 1), (2, 0), "the next one in the line");
        assert_eq!(go(&text("a ( b"), (0, 0), Act::Bracket, None, Arg::None, &mut None), None);
        let o = |at, around, c, n| object(&text(s), at, around, c, n).unwrap();
        assert_eq!(o((0, 7), false, '(', 1), ((0, 7), (0, 8), false));
        assert_eq!(o((0, 7), true, 'b', 2), ((0, 1), (0, 15), false));
        assert_eq!(o((0, 12), true, ']', 1), ((0, 11), (0, 14), false));
        assert_eq!(o((1, 2), false, 'B', 1), ((1, 0), (1, 6), true), "whole lines between the two");
        assert_eq!(o((1, 2), true, '{', 1), ((0, 16), (2, 1), false));
        assert_eq!(object(&text("no"), (0, 0), false, '(', 1), None);
    }

    #[test]
    fn objects() {
        let o = |s: &str, at, around, c| object(&text(s), at, around, c, 1).map(|(a, e, l)| (a.1, e.1, l));
        assert_eq!(o("one two  three", (0, 5), false, 'w'), Some((4, 7, false)));
        assert_eq!(o("one two  three", (0, 5), true, 'w'), Some((4, 9, false)));
        assert_eq!(o("one two", (0, 5), true, 'w'), Some((3, 7, false)), "the spaces before it");
        assert_eq!(o("a-b c", (0, 0), false, 'W'), Some((0, 3, false)));
        assert_eq!(o("", (0, 0), false, 'w'), None);
        assert_eq!(o("x = \"a \\\" b\" + 1", (0, 0), false, '"'), Some((5, 11, false)));
        assert_eq!(o("x = \"a\" + 1", (0, 5), true, '"'), Some((4, 8, false)));
        assert_eq!(object(&text("a\nb\n\n\nc"), (1, 0), false, 'p', 1), Some(((0, 0), (1, 1), true)));
        assert_eq!(object(&text("a\nb\n\n\nc"), (1, 0), true, 'p', 1), Some(((0, 0), (3, 0), true)));
        assert_eq!(object(&text("a\n\nc"), (2, 0), true, 'p', 1), Some(((1, 0), (2, 1), true)));
    }

    #[test]
    fn wide_letters_are_one_step() {
        let t = Text(vec!["a日\0本\0b".chars().collect()]);
        let step = |at, act| go(&t, (0, at), act, None, Arg::None, &mut None).unwrap().0 .1;
        assert_eq!((step(0, Act::Right), step(1, Act::Right), step(3, Act::Right)), (1, 3, 5));
        assert_eq!((step(5, Act::Left), step(3, Act::Left)), (3, 1));
        assert_eq!(stand(&t, (3, 2)), (0, 1));
        assert_eq!(word_here(&t, (0, 0)).unwrap(), "a日本b");
    }
}
