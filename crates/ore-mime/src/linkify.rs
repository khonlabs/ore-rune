//! Plain text as HTML: escaped, with its web addresses made links, and, a line at a time, with the
//! spaces it was typed with.

use std::ops::Range;

use ore_core::document::web_addresses;

/// How many spaces a tab goes as.
const TAB: usize = 4;

/// `text` escaped for HTML that shows its spaces as they are (`white-space: pre-wrap`), with every
/// `http://` and `https://` address a link.
pub fn to_html(text: &str) -> String {
    linked(text, |run, html| escape_into(&text[run], html))
}

/// `line`, one line of text, as HTML with its spaces kept ([`line_into`]) and every `http://` and
/// `https://` address a link.
pub fn line_to_html(line: &str) -> String {
    linked(line, |run, html| line_into(line, run, html))
}

/// `text` as `write` writes each run of it, every web address a link. Addresses are found in the
/// text as written, then escaped: found after escaping, `<https://x.example>` would link to
/// `https://x.example&gt;`. Linear however the text is crafted.
fn linked(text: &str, write: impl Fn(Range<usize>, &mut String)) -> String {
    let mut html = String::with_capacity(text.len());
    let mut copied = 0;
    for link in web_addresses(text) {
        write(copied..link.start, &mut html);
        copied = link.end;
        html.push_str("<a href=\"");
        escape_into(&text[link.clone()], &mut html);
        html.push_str("\">");
        write(link, &mut html);
        html.push_str("</a>");
    }
    write(copied..text.len(), &mut html);
    html
}

/// Appends the run `run` of `line`, one line of text, escaped, with the line's spaces as they were
/// typed. HTML shows spaces in a row as one and those a line starts with not at all, so they go as
/// Gmail writes them: every other one, back from the last, as one that stays (`&nbsp;`), the first
/// of the line always. The last stays plain, for a line to break there. A tab goes as [`TAB`]
/// spaces.
pub fn line_into(line: &str, run: Range<usize>, html: &mut String) {
    const GAP: [char; 2] = [' ', '\t'];
    let mut at = run.start;
    while let Some(found) = line[at..run.end].find(GAP) {
        escape_into(&line[at..at + found], html);
        at += found;
        // The gap may start in the run before this one, and go on into the next.
        let start = line[..at].trim_end_matches(GAP).len();
        let end = line.len() - line[at..].trim_start_matches(GAP).len();
        let until = end.min(run.end);
        let (before, here, after) = (width(&line[start..at]), width(&line[at..until]), width(&line[until..end]));
        for left in (after..after + here).rev() {
            let first_of_line = start == 0 && before == 0 && left + 1 == after + here;
            html.push_str(if left % 2 == 1 || first_of_line { "&nbsp;" } else { " " });
        }
        at = until;
    }
    escape_into(&line[at..run.end], html);
}

/// How many spaces `gap`, spaces and tabs, goes as.
fn width(gap: &str) -> usize {
    gap.bytes().map(|byte| if byte == b'\t' { TAB } else { 1 }).sum()
}

/// Appends `text` escaped for an element's content or a quoted attribute value.
pub fn escape_into(text: &str, html: &mut String) {
    for c in text.chars() {
        match c {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '"' => html.push_str("&quot;"),
            _ => html.push(c),
        }
    }
}

#[cfg(test)]
mod tests;
