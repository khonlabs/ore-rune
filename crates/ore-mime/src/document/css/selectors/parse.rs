//! Selectors as a sheet writes them, read into [`Selector`]s.
//!
//! An escaped character (`.sm\:w-full`) is read as the character it stands for, never as one that
//! ends a name: [`set_aside`] keeps it apart where no name's end is looked for until the name is whole.

use std::borrow::Cow;

use super::super::split_outside;
use super::{AttrMatcher, AttrOp, Combinator, Compound, Generated, Pseudo, Selector, add_spec};

/// The most compounds kept in one selector: `.a .b > tr + tr > td.c` is five.
const MAX_COMPOUNDS: usize = 16;

/// Where the characters a page escapes are set aside: a plane no text is written in.
const SET_ASIDE: u32 = 0xF_0000;

/// `text` with each escape, `\:` or `\3a `, as one character set aside.
fn set_aside(text: &str) -> Cow<'_, str> {
    if !text.contains('\\') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let mut digits = String::new();
        while let Some(digit) = rest.next_if(|c| digits.len() < 6 && c.is_ascii_hexdigit()) {
            digits.push(digit);
        }
        let escaped = if digits.is_empty() {
            rest.next()
        } else {
            rest.next_if(char::is_ascii_whitespace);
            u32::from_str_radix(&digits, 16).ok().and_then(char::from_u32)
        };
        let aside = |c: char| char::from_u32(SET_ASIDE + u32::from(c)).filter(|_| u32::from(c) < 0xFFFE).unwrap_or(c);
        out.extend(escaped.map(aside));
    }
    Cow::Owned(out)
}

/// `name` with the characters set aside in it back.
fn restored(name: &str) -> String {
    name.chars().map(|c| u32::from(c).checked_sub(SET_ASIDE).and_then(char::from_u32).unwrap_or(c)).collect()
}

impl Selector {
    /// Parses one selector; `None` when it uses syntax or pseudo-classes a mail reader never
    /// matches.
    pub fn parse(text: &str) -> Option<Self> {
        let text = set_aside(text.trim());
        let (generated, text) = generated(&text);
        let mut compounds = Vec::new();
        let mut combinator = Combinator::First;
        let mut rest = &*text;
        while !rest.is_empty() {
            if compounds.len() >= MAX_COMPOUNDS {
                // A selector longer than any page writes is one nothing matches.
                let never = Compound { pseudos: vec![Pseudo::Never], ..Compound::default() };
                compounds = vec![(never, Combinator::First)];
                break;
            }
            let end = compound_end(rest)?;
            if end == 0 {
                return None;
            }
            compounds.push((Compound::parse(&rest[..end], 0)?, combinator));
            let after = rest[end..].trim_start();
            if after.is_empty() {
                break;
            }
            (combinator, rest) = match after.as_bytes().first().copied() {
                Some(b'>') => (Combinator::Child, after[1..].trim_start()),
                Some(b'+') => (Combinator::NextSibling, after[1..].trim_start()),
                Some(b'~') => (Combinator::SubsequentSibling, after[1..].trim_start()),
                _ => (Combinator::Descendant, after),
            };
            if rest.is_empty() {
                return None;
            }
        }
        if compounds.is_empty() {
            return None;
        }
        // A box in an element weighs as an element's name does.
        let weight = (0, 0, u16::from(generated.is_some()));
        let specificity = compounds.iter().fold(weight, |acc, (compound, _)| add_spec(acc, compound.specificity()));
        Some(Self { compounds, specificity, generated })
    }
}

/// What of an element `selector` styles, and the selector of the element: `.x::before`, and
/// `.x:before` as it was first written.
fn generated(selector: &str) -> (Option<Generated>, Cow<'_, str>) {
    let ends = [("before", Generated::Before), ("after", Generated::After)];
    let found = ends.into_iter().find_map(|(name, generated)| {
        let (element, end) = selector.split_at_checked(selector.len().checked_sub(name.len())?)?;
        let element = end.eq_ignore_ascii_case(name).then_some(element)?.strip_suffix(':')?;
        Some((generated, element.strip_suffix(':').unwrap_or(element)))
    });
    match found {
        // Any element's, inside or beside whatever is written before it.
        Some((generated, element)) if element.is_empty() || element.ends_with([' ', '\t', '\n', '>', '+', '~']) => {
            (Some(generated), Cow::Owned(format!("{element}*")))
        }
        Some((generated, element)) => (Some(generated), Cow::Borrowed(element)),
        None => (None, Cow::Borrowed(selector)),
    }
}

impl Compound {
    /// Parses one compound (`td.cell#main[align="right"]:first-child`), inside `depth` others.
    fn parse(text: &str, depth: usize) -> Option<Self> {
        if text.is_empty() {
            return None;
        }
        let mut compound = Self::default();
        let name_end = text.find(['.', '#', ':', '[']).unwrap_or(text.len());
        let name = &text[..name_end];
        match name {
            "" | "*" => {}
            name if is_ident(name) => compound.name = Some(name.to_ascii_lowercase()),
            _ => return None,
        }
        let mut rest = &text[name_end..];
        while let Some(marker) = rest.chars().next() {
            match marker {
                '.' | '#' => {
                    let body = &rest[1..];
                    let end = next_token_boundary(body);
                    let word = &body[..end];
                    if !is_ident(word) {
                        return None;
                    }
                    if marker == '.' {
                        compound.classes.push(restored(word));
                    } else {
                        compound.id = Some(restored(word));
                    }
                    rest = &body[end..];
                }
                '[' => {
                    let close = bracket_end(&rest[1..], '[', ']')?;
                    compound.attributes.push(AttrMatcher::parse(&rest[1..1 + close])?);
                    rest = &rest[1 + close + 1..];
                }
                ':' => {
                    let body = &rest[1..];
                    let (pseudo, after) = match body.strip_prefix(':') {
                        Some(part) => (Pseudo::part(part)?, ""),
                        None => Pseudo::parse(body, depth)?,
                    };
                    compound.pseudos.push(pseudo);
                    rest = after;
                }
                _ => return None,
            }
        }
        Some(compound)
    }
}

impl AttrMatcher {
    fn parse(inside: &str) -> Option<Self> {
        let inside = inside.trim();
        if inside.is_empty() {
            return None;
        }
        let op_at = inside.find(['=', '~', '|', '^', '$', '*']);
        let Some(at) = op_at else {
            return is_ident(inside).then(|| Self { name: inside.to_ascii_lowercase(), op: None });
        };
        let name = inside[..at].trim();
        if !is_ident(name) {
            return None;
        }
        let after_name = &inside[at..];
        const OPS: [(&str, AttrOp); 6] = [
            ("~=", AttrOp::Word),
            ("|=", AttrOp::DashPrefix),
            ("^=", AttrOp::Prefix),
            ("$=", AttrOp::Suffix),
            ("*=", AttrOp::Substring),
            ("=", AttrOp::Exact),
        ];
        let (op, val_rest) = OPS.iter().find_map(|&(pat, op)| after_name.strip_prefix(pat).map(|r| (op, r)))?;
        let (value, ignore_case) = parse_attr_value(val_rest.trim())?;
        Some(Self { name: name.to_ascii_lowercase(), op: Some((op, restored(&value), ignore_case)) })
    }
}

fn parse_attr_value(rest: &str) -> Option<(String, bool)> {
    if let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        let after_open = &rest[1..];
        let close = after_open.find(quote)?;
        let value = after_open[..close].to_owned();
        let flag = after_open[close + 1..].trim();
        let ignore_case = match flag {
            "" | "s" | "S" => false,
            "i" | "I" => true,
            _ => return None,
        };
        return Some((value, ignore_case));
    }
    let mut parts = rest.split_ascii_whitespace();
    let value = parts.next()?.to_owned();
    let ignore_case = match parts.next() {
        None | Some("s" | "S") => false,
        Some("i" | "I") => true,
        Some(_) => return None,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((value, ignore_case))
}

impl Pseudo {
    /// A part of an element a browser draws (`::first-line`), which is no box of a document: `None`
    /// for one a browser doesn't know.
    fn part(name: &str) -> Option<Self> {
        const PARTS: [&str; 9] = [
            "first-line",
            "first-letter",
            "selection",
            "marker",
            "placeholder",
            "backdrop",
            "cue",
            "file-selector-button",
            "details-content",
        ];
        let name = name.to_ascii_lowercase();
        (PARTS.contains(&name.as_str()) || name.starts_with("-webkit-")).then_some(Self::Never)
    }

    /// The pseudo-class `body` starts with, inside `depth` others, and what follows it.
    fn parse(body: &str, depth: usize) -> Option<(Self, &str)> {
        let end = next_pseudo_name_end(body);
        let name = body[..end].to_ascii_lowercase();
        let after_name = &body[end..];
        if let Some(after_paren) = after_name.strip_prefix('(') {
            let close = bracket_end(after_paren, '(', ')')?;
            let arg = after_paren[..close].trim();
            let tail = &after_paren[close + 1..];
            let pseudo = match name.as_str() {
                "not" => Self::Not(compounds(arg, depth)?),
                "is" | "matches" | "any" | "-webkit-any" | "-moz-any" => {
                    Self::Is { any: compounds(arg, depth)?, weighs: true }
                }
                "where" => Self::Is { any: compounds(arg, depth)?, weighs: false },
                "nth-child" => parse_nth(arg, false, false)?,
                "nth-last-child" => parse_nth(arg, true, false)?,
                "nth-of-type" => parse_nth(arg, false, true)?,
                "nth-last-of-type" => parse_nth(arg, true, true)?,
                _ => return None,
            };
            return Some((pseudo, tail));
        }
        let pseudo = match name.as_str() {
            "link" | "any-link" => Self::Link,
            "root" | "scope" => Self::Root,
            "checked" => Self::Checked,
            // What the person or the page's scripts would do to it: nothing, as the page is read.
            "hover" | "focus" | "active" | "visited" | "focus-within" | "focus-visible" | "target" | "disabled"
            | "enabled" | "default" | "indeterminate" | "required" | "optional" | "valid" | "invalid" | "in-range"
            | "out-of-range" | "read-only" | "read-write" | "placeholder-shown" | "autofill" | "fullscreen"
            | "modal" | "defined" | "first-line" | "first-letter" | "-webkit-autofill" => Self::Never,
            "empty" => Self::Empty,
            "first-child" => Self::NthChild { step: 0, offset: 1, from_end: false, of_type: false },
            "last-child" => Self::NthChild { step: 0, offset: 1, from_end: true, of_type: false },
            "only-child" => Self::Only { of_type: false },
            "first-of-type" => Self::NthChild { step: 0, offset: 1, from_end: false, of_type: true },
            "last-of-type" => Self::NthChild { step: 0, offset: 1, from_end: true, of_type: true },
            "only-of-type" => Self::Only { of_type: true },
            _ => return None,
        };
        Some((pseudo, after_name))
    }
}

/// The compounds of a list in a pseudo-class's brackets: `None` when one isn't a compound alone.
fn compounds(list: &str, depth: usize) -> Option<Vec<Compound>> {
    if depth >= MAX_COMPOUNDS {
        return None;
    }
    split_outside(list, ',').map(|one| Compound::parse(one.trim(), depth + 1)).collect()
}

/// Parses `odd`, `even`, `3`, `2n`, `2n+1`, `-n+3`, etc.
fn parse_nth(arg: &str, from_end: bool, of_type: bool) -> Option<Pseudo> {
    let clean: String = arg.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let lower = clean.to_ascii_lowercase();
    let (step, offset) = match lower.as_str() {
        "odd" => (2, 1),
        "even" => (2, 0),
        s => match s.split_once('n') {
            None => (0, s.parse::<i32>().ok()?),
            Some((a, b)) => {
                let step = match a {
                    "" | "+" => 1,
                    "-" => -1,
                    a => a.parse::<i32>().ok()?,
                };
                let offset = if b.is_empty() { 0 } else { b.parse::<i32>().ok()? };
                (step, offset)
            }
        },
    };
    Some(Pseudo::NthChild { step, offset, from_end, of_type })
}

/// Whether `word` is a name as CSS writes one: of letters, digits, `-`, `_` and anything past ASCII,
/// what is set aside included, and not starting as a number.
fn is_ident(word: &str) -> bool {
    let starts = word.strip_prefix('-').unwrap_or(word).starts_with(|c: char| !c.is_ascii_digit());
    starts && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || !c.is_ascii())
}

fn next_token_boundary(text: &str) -> usize {
    text.find(['.', '#', ':', '[']).unwrap_or(text.len())
}

fn next_pseudo_name_end(text: &str) -> usize {
    text.find(['.', '#', ':', '[', '(']).unwrap_or(text.len())
}

/// Byte offset where the current compound selector ends (at whitespace or `>`, `+`, `~` outside
/// `[…]` and `(…)`).
fn compound_end(text: &str) -> Option<usize> {
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut quote: Option<char> = None;
    for (index, c) in text.char_indices() {
        match (quote, c) {
            (Some(open), ch) if ch == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '[') => bracket += 1,
            (None, ']') => bracket = bracket.saturating_sub(1),
            (None, '(') => paren += 1,
            (None, ')') => paren = paren.saturating_sub(1),
            (None, c) if paren == 0 && bracket == 0 && (c.is_whitespace() || matches!(c, '>' | '+' | '~')) => {
                return Some(index);
            }
            _ => {}
        }
    }
    (paren == 0 && bracket == 0 && quote.is_none()).then_some(text.len())
}

/// Closing delimiter index matching `open_ch` right before `text`, skipping quoted strings.
fn bracket_end(text: &str, open_ch: char, close_ch: char) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    for (index, c) in text.char_indices() {
        match (quote, c) {
            (Some(q), ch) if ch == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, ch) if ch == open_ch => depth += 1,
            (None, ch) if ch == close_ch && depth == 0 => return Some(index),
            (None, ch) if ch == close_ch => depth -= 1,
            _ => {}
        }
    }
    None
}
