//! The person's text as they formatted it ([`ore_core::Formatting`]), as HTML the way Gmail
//! writes it: a `<div>` a line, `<div><br></div>` for a blank one; lists as `<ul>` and `<ol>`,
//! a nested list inside the one it nests in, a line break in an item a `<br>`; a quote's lines in
//! a `<blockquote>` set apart by a grey line, as Gmail sets one; and each run of text in the marks
//! over it, a link outermost, then its colour, then bold, italic, underline and strikethrough; a
//! picture as an `<img>` of its Content-ID, in place of the words that name it. Web and mail
//! addresses typed outside a link are links, each whole however it is formatted, and spaces stay as
//! typed ([`linkify`](crate::linkify)).

use std::collections::HashMap;
use std::ops::Range;

use ore_core::Formatting;
use ore_core::document::{LinkSpan, typed_links};
use ore_core::formatting::{Line, Mark, Marked};

use crate::enclosing::QUOTE_STYLE;
use crate::linkify::{escape_into, line_into};

/// `text`, formatted as `formatting` says, as HTML; blank lines at its end left out.
pub fn html(text: &str, formatting: &Formatting) -> String {
    let mut lines: Vec<(Range<usize>, Line)> = Vec::new();
    let mut start = 0;
    for (index, line) in text.split('\n').enumerate() {
        lines.push((start..start + line.len(), formatting.line(index)));
        start += line.len() + 1;
    }
    while lines.last().is_some_and(|(range, line)| range.is_empty() && *line == Line::Paragraph) {
        lines.pop();
    }
    let mut html = String::with_capacity(text.len() * 2);
    let mut lists: Vec<&str> = Vec::new();
    let mut quoting = false;
    let mut lines = lines.into_iter().peekable();
    while let Some((range, line)) = lines.next() {
        let list = match line {
            Line::Bullet(level) => Some(("ul", usize::from(level))),
            Line::Numbered(level) => Some(("ol", usize::from(level))),
            Line::Paragraph | Line::Quote | Line::Continued => None,
        };
        let depth = list.map_or(0, |(_, level)| level + 1);
        while lists.len() > depth || list.is_some_and(|(tag, _)| lists.len() == depth && lists.last() != Some(&tag)) {
            close(lists.pop(), &mut html);
        }
        if quoting != (line == Line::Quote) {
            html.push_str(if quoting { "</blockquote>" } else { "<blockquote style=\"" });
            if !quoting {
                html.push_str(QUOTE_STYLE);
                html.push_str("\">");
            }
            quoting = !quoting;
        }
        let (open, end) = match list {
            Some((tag, _)) => {
                while lists.len() < depth {
                    html.push('<');
                    html.push_str(tag);
                    html.push('>');
                    lists.push(tag);
                }
                ("<li>", "</li>")
            }
            None => ("<div>", "</div>"),
        };
        html.push_str(open);
        let mut blank = range.is_empty();
        inline(text, range, formatting, &mut html);
        while let Some((range, _)) = lines.next_if(|(_, next)| list.is_some() && *next == Line::Continued) {
            html.push_str("<br>");
            blank = range.is_empty();
            inline(text, range, formatting, &mut html);
        }
        // A break at the end shows no line after it, so a blank last line takes one of its own.
        html.push_str(if blank { "<br>" } else { "" });
        html.push_str(end);
    }
    while let Some(tag) = lists.pop() {
        close(Some(tag), &mut html);
    }
    if quoting {
        html.push_str("</blockquote>");
    }
    html
}

fn close(list: Option<&str>, html: &mut String) {
    if let Some(tag) = list {
        html.push_str("</");
        html.push_str(tag);
        html.push('>');
    }
}

/// The run `range` of `text`, one line, in the marks over each part of it.
fn inline(text: &str, range: Range<usize>, formatting: &Formatting, html: &mut String) {
    let Some(line) = text.get(range.clone()) else { return };
    let typed = typed(line, range.start, formatting);
    let mut cuts = vec![range.start, range.end];
    let marked = formatting.marks_over(range.clone()).map(|marked| &marked.range);
    for over in marked.chain(typed.iter().map(|link| &link.range)) {
        cuts.extend([over.start, over.end].into_iter().filter(|at| range.contains(at) && text.is_char_boundary(*at)));
    }
    cuts.sort_unstable();
    cuts.dedup();
    for run in cuts.windows(2) {
        let run = run[0]..run[1];
        let over: Vec<&Marked> = formatting.marks_over(run.clone()).collect();
        let marks: Vec<&Mark> = over.iter().map(|marked| &marked.mark).collect();
        let typed = || typed.iter().find(|link| link.range.contains(&run.start)).map(|link| link.href.as_str());
        let link = marks
            .iter()
            .find_map(|mark| match mark {
                Mark::Link(href) => Some(href.as_str()),
                _ => None,
            })
            .or_else(typed);
        if let Some(picture) = over.iter().find(|marked| matches!(marked.mark, Mark::Picture { .. })) {
            if run.start == picture.range.start
                && let (Mark::Picture { id, width }, Some(named)) = (&picture.mark, text.get(picture.range.clone()))
            {
                link_into(link, html);
                picture_into(id, *width, named, html);
                html.push_str(if link.is_some() { "</a>" } else { "" });
            }
            continue;
        }
        let color = marks.iter().find_map(|mark| match mark {
            Mark::Color(color) => Some(color.as_str()),
            _ => None,
        });
        let mut closing: Vec<&str> = Vec::new();
        link_into(link, html);
        closing.extend(link.map(|_| "</a>"));
        if let Some(color) = color {
            html.push_str("<font color=\"");
            escape_into(color, html);
            html.push_str("\">");
            closing.push("</font>");
        }
        for (mark, open, close) in [
            (Mark::Bold, "<b>", "</b>"),
            (Mark::Italic, "<i>", "</i>"),
            (Mark::Underline, "<u>", "</u>"),
            (Mark::Strike, "<s>", "</s>"),
        ] {
            if marks.contains(&&mark) {
                html.push_str(open);
                closing.push(close);
            }
        }
        line_into(line, run.start - range.start..run.end - range.start, html);
        for close in closing.into_iter().rev() {
            html.push_str(close);
        }
    }
}

/// The links `line`, which starts at `start` of the text, has typed out ([`typed_links`]), none of them
/// under a link the person set, which goes where they said.
fn typed(line: &str, start: usize, formatting: &Formatting) -> Vec<LinkSpan> {
    let is_link = |marked: &Marked| matches!(marked.mark, Mark::Link(_));
    typed_links(line)
        .into_iter()
        .map(|link| LinkSpan { range: start + link.range.start..start + link.range.end, ..link })
        .filter(|link| !formatting.marks_over(link.range.clone()).any(is_link))
        .collect()
}

/// The start of what is under `link`, when it is under one.
fn link_into(link: Option<&str>, html: &mut String) {
    if let Some(href) = link {
        html.push_str("<a href=\"");
        escape_into(href, html);
        html.push_str("\">");
    }
}

/// The name of the file of each picture `formatting` sets in `text`, by Content-ID.
pub fn picture_names<'t>(text: &'t str, formatting: &'t Formatting) -> HashMap<&'t str, &'t str> {
    let named = formatting.marks.iter().filter_map(|marked| match &marked.mark {
        Mark::Picture { id, .. } => Some((id.as_str(), picture_name(text.get(marked.range.clone())?))),
        _ => None,
    });
    named.collect()
}

/// The file `named`, the words `[image: name]` a picture is set over, names: nothing where they are others.
fn picture_name(named: &str) -> &str {
    named.strip_prefix("[image: ").and_then(|rest| rest.strip_suffix(']')).unwrap_or_default()
}

/// The picture `id` as an `<img>` naming its file, from the words `named` it is set over ([`picture_name`]):
/// `width` points wide where the person made it so, and never wider than what it is read in. The width is
/// an attribute, which Outlook goes by and styles don't reach.
fn picture_into(id: &str, width: Option<u32>, named: &str, html: &mut String) {
    html.push_str("<img src=\"cid:");
    escape_into(id, html);
    html.push_str("\" alt=\"");
    escape_into(picture_name(named), html);
    html.push('"');
    if let Some(width) = width {
        html.push_str(&format!(" width=\"{width}\""));
    }
    html.push_str(" style=\"max-width:100%\">");
}

#[cfg(test)]
mod tests;
