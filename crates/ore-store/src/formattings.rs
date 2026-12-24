//! How the person formatted a draft's text ([`Formatting`]), kept in one column of the draft's or
//! the outbox message's row: nothing when it formats nothing, else a list ([`list`]) of what each
//! line is, then each mark, itself a list of its start, its end, its kind and, for a link, a colour
//! or a picture, its value; then how wide a picture shows, where that isn't its own size.

use std::ops::Range;

use ore_core::Formatting;
use ore_core::formatting::{Line, Mark, Marked};

use crate::Error;
use crate::codec::{items, list};

/// `formatting` in its column; `None` when it formats nothing.
pub(crate) fn column(formatting: &Formatting) -> Option<String> {
    if formatting.is_plain() {
        return None;
    }
    let lines: Vec<String> = formatting.lines.iter().map(line).collect();
    let mut fields = vec![lines.join(" ")];
    fields.extend(formatting.marks.iter().map(|marked| {
        let (kind, value) = match &marked.mark {
            Mark::Bold => ("bold", None),
            Mark::Italic => ("italic", None),
            Mark::Underline => ("underline", None),
            Mark::Strike => ("strike", None),
            Mark::Link(href) => ("link", Some(href.clone())),
            Mark::Color(color) => ("color", Some(color.clone())),
            Mark::Picture { id, .. } => ("picture", Some(id.clone())),
        };
        let mut mark = vec![marked.range.start.to_string(), marked.range.end.to_string(), kind.to_owned()];
        mark.extend(value);
        if let Mark::Picture { width: Some(width), .. } = marked.mark {
            mark.push(width.to_string());
        }
        list(&mark)
    }));
    Some(list(&fields))
}

/// The formatting [`column`] wrote.
pub(crate) fn read(column: Option<String>) -> Result<Formatting, Error> {
    let Some(column) = column else { return Ok(Formatting::default()) };
    let mut fields = items::<String>(&column)?.into_iter();
    let lines = fields.next().ok_or_else(|| corrupt("formatting without its lines"))?;
    let lines = lines.split_whitespace().map(line_of).collect::<Result<_, _>>()?;
    let marks = fields.map(|mark| mark_of(&mark)).collect::<Result<_, _>>()?;
    Ok(Formatting { marks, lines })
}

fn line(line: &Line) -> String {
    match line {
        Line::Paragraph => "p".to_owned(),
        Line::Bullet(level) => format!("b{level}"),
        Line::Numbered(level) => format!("n{level}"),
        Line::Quote => "q".to_owned(),
        Line::Continued => "c".to_owned(),
    }
}

fn line_of(token: &str) -> Result<Line, Error> {
    let level = |digits: &str| digits.parse::<u8>().map_err(|_| corrupt("a list's level"));
    match token.split_at(1) {
        ("p", "") => Ok(Line::Paragraph),
        ("q", "") => Ok(Line::Quote),
        ("c", "") => Ok(Line::Continued),
        ("b", digits) => Ok(Line::Bullet(level(digits)?)),
        ("n", digits) => Ok(Line::Numbered(level(digits)?)),
        _ => Err(corrupt("a line formatted as nothing known")),
    }
}

fn mark_of(column: &str) -> Result<Marked, Error> {
    let fields = items::<String>(column)?;
    let at = |field: Option<&String>| -> Result<usize, Error> {
        field.and_then(|field| field.parse().ok()).ok_or_else(|| corrupt("where a mark is"))
    };
    let (start, end) = (at(fields.first())?, at(fields.get(1))?);
    let (value, width) = (fields.get(3).cloned(), fields.get(4));
    let mark = match (fields.get(2).map(String::as_str), value) {
        (Some("bold"), None) => Mark::Bold,
        (Some("italic"), None) => Mark::Italic,
        (Some("underline"), None) => Mark::Underline,
        (Some("strike"), None) => Mark::Strike,
        (Some("link"), Some(href)) => Mark::Link(href),
        (Some("color"), Some(color)) => Mark::Color(color),
        (Some("picture"), Some(id)) => {
            let width = width.map(|width| width.parse().map_err(|_| corrupt("how wide a picture is"))).transpose()?;
            return marked(start..end, fields.len() <= 5, Mark::Picture { id, width });
        }
        _ => return Err(corrupt("a mark of nothing known")),
    };
    marked(start..end, fields.len() <= 4, mark)
}

/// `mark` over `range`, when it is over anything and its column says `no_more` than it takes.
fn marked(range: Range<usize>, no_more: bool, mark: Mark) -> Result<Marked, Error> {
    if range.is_empty() || !no_more {
        return Err(corrupt("a mark over nothing"));
    }
    Ok(Marked { range, mark })
}

fn corrupt(what: &str) -> Error {
    Error::Corrupt(what.to_owned())
}

#[cfg(test)]
mod tests;
