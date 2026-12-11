//! A document's blocks written out as text: as Markdown ([`markdown`]), for a transcript of a
//! conversation, or as plain text ([`plain`]), as a message's words copy. Pictures are their words
//! alone, never their addresses: a picture on the web loaded from a pasted transcript would tell
//! its sender the message was read.

use std::ops::Range;

use super::{Atom, Block, Image, ListKind, Style, Table, Text};

/// `blocks` as Markdown: paragraphs a blank line apart, headings, lists, quotes, code, tables and
/// links as Markdown writes them, and bold, italic, strikethrough and code within the text. A line
/// break within a paragraph stays one.
pub fn markdown<'a>(blocks: impl IntoIterator<Item = &'a Block>) -> String {
    Writer { flavor: Flavor::Markdown }.blocks(blocks)
}

/// `blocks` as plain text, as the reader copies them: paragraphs a blank line apart, list items
/// behind their bullets or numbers, quotes behind "> ", a table's cells a tab apart.
pub fn plain<'a>(blocks: impl IntoIterator<Item = &'a Block>) -> String {
    Writer { flavor: Flavor::Plain }.blocks(blocks)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flavor {
    Markdown,
    Plain,
}

struct Writer {
    flavor: Flavor,
}

impl Writer {
    fn blocks<'a>(&self, blocks: impl IntoIterator<Item = &'a Block>) -> String {
        let written: Vec<String> =
            blocks.into_iter().map(|block| self.block(block)).filter(|w| !w.is_empty()).collect();
        written.join("\n\n")
    }

    fn block(&self, block: &Block) -> String {
        let markdown = self.flavor == Flavor::Markdown;
        match block {
            Block::Paragraph(text) => self.text(text).trim().to_owned(),
            Block::Heading(heading) if markdown => {
                let level = usize::from(heading.level.clamp(1, 6));
                format!("{} {}", "#".repeat(level), self.text(&heading.text).trim())
            }
            Block::Heading(heading) => heading.text.content().trim().to_owned(),
            Block::Preformatted(text) if markdown => {
                let fence = "`".repeat(longest_run(text.content(), '`').max(2) + 1);
                format!("{fence}\n{}\n{fence}", text.content().trim_end_matches('\n'))
            }
            Block::Preformatted(text) => text.content().trim_end_matches('\n').to_owned(),
            Block::Quote(inner) => prefixed(&self.blocks(inner), "> ", ">"),
            Block::List(list) => {
                let items = list.items.iter().enumerate().map(|(n, item)| {
                    let marker = match (list.kind, self.flavor) {
                        (ListKind::Bullets, Flavor::Markdown) => "-".to_owned(),
                        (ListKind::Bullets, Flavor::Plain) => "•".to_owned(),
                        (ListKind::Numbers { start }, _) => format!("{}.", u64::from(start) + n as u64),
                    };
                    let indent = " ".repeat(marker.chars().count() + 1);
                    let item = self.blocks(item);
                    let mut lines = item.lines();
                    let first = format!("{marker} {}", lines.next().unwrap_or_default());
                    let rest =
                        lines.map(|line| if line.is_empty() { String::new() } else { format!("{indent}{line}") });
                    std::iter::once(first).chain(rest).collect::<Vec<_>>().join("\n")
                });
                items.collect::<Vec<_>>().join("\n")
            }
            Block::Table(table) => self.table(table),
            Block::Image(image) => words(image),
            // Pictures in a line, side by side in the text; boxes in it, one after another.
            Block::Inline(atoms) => {
                let apart = if atoms.iter().any(|atom| matches!(atom, Atom::Frame(_))) { "\n\n" } else { " " };
                let written = atoms.iter().map(|atom| match atom {
                    Atom::Image(image) => words(image),
                    Atom::Frame(frame) => self.blocks(&frame.blocks),
                });
                written.filter(|w| !w.is_empty()).collect::<Vec<_>>().join(apart)
            }
            Block::Frame(frame) => self.blocks(&frame.blocks),
            Block::Row(row) => self.blocks(row.items.iter().flat_map(|item| &item.blocks)),
            Block::Rule if markdown => "---".to_owned(),
            Block::Rule | Block::Space(_) => String::new(),
        }
    }

    /// A table as Markdown writes one, its first row its head; plain, its cells a tab apart.
    fn table(&self, table: &Table) -> String {
        let markdown = self.flavor == Flavor::Markdown;
        let cell = |blocks: &[Block]| {
            let words = self.blocks(blocks).replace('\n', " ");
            if markdown { words.replace('|', "\\|") } else { words }
        };
        let rows: Vec<Vec<String>> = table
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .flat_map(|c| std::iter::once(cell(&c.blocks)).chain((1..c.span).map(|_| String::new())))
                    .collect()
            })
            .collect();
        if !markdown {
            return rows.iter().map(|row| row.join("\t")).collect::<Vec<_>>().join("\n");
        }
        let columns = table.columns().max(1);
        let line = |row: &[String]| {
            let cells = (0..columns).map(|n| row.get(n).map_or("", String::as_str));
            format!("| {} |", cells.collect::<Vec<_>>().join(" | "))
        };
        let mut lines = Vec::with_capacity(rows.len() + 1);
        for (n, row) in rows.iter().enumerate() {
            lines.push(line(row));
            if n == 0 {
                lines.push(format!("|{}", " --- |".repeat(columns)));
            }
        }
        lines.join("\n")
    }

    /// `text` with its styles, links, pictures and inline boxes, as the flavor writes them.
    fn text(&self, text: &Text) -> String {
        let content = text.content();
        let mut out = String::with_capacity(content.len());
        let pictures = text.pictures();
        let boxes = text.boxes();
        let markdown = self.flavor == Flavor::Markdown;
        let box_words = |frame: &super::Frame| -> String {
            let inner = self.blocks(&frame.blocks).replace('\n', " ");
            let inner = inner.trim();
            if inner.is_empty() {
                return String::new();
            }
            match (markdown, &frame.link) {
                (true, Some(href)) => format!("[{inner}]({})", href.as_str()),
                _ => inner.to_owned(),
            }
        };
        // Writes the pictures and inline boxes standing in `range` of the text, each before the
        // character it stands at, and the text between them as `write` does.
        let mut write_between = |out: &mut String, range: Range<usize>, write: &dyn Fn(&str) -> String| {
            let mut from = range.start;
            let mut pi = pictures.partition_point(|p| p.at < range.start);
            let mut bi = boxes.partition_point(|b| b.at < range.start);
            loop {
                let p_at = pictures.get(pi).filter(|p| p.at < range.end).map(|p| p.at);
                let b_at = boxes.get(bi).filter(|b| b.at < range.end).map(|b| b.at);
                match (p_at, b_at) {
                    (None, None) => break,
                    (Some(at), None) => {
                        out.push_str(&write(&content[from..at]));
                        stand(out, &words(&pictures[pi].image), content[at..].chars().next());
                        from = at;
                        pi += 1;
                    }
                    (None, Some(at)) => {
                        out.push_str(&write(&content[from..at]));
                        stand(out, &box_words(&boxes[bi].frame), content[at..].chars().next());
                        from = at;
                        bi += 1;
                    }
                    (Some(pa), Some(ba)) if pa <= ba => {
                        out.push_str(&write(&content[from..pa]));
                        stand(out, &words(&pictures[pi].image), content[pa..].chars().next());
                        from = pa;
                        pi += 1;
                    }
                    (Some(_), Some(ba)) => {
                        out.push_str(&write(&content[from..ba]));
                        stand(out, &box_words(&boxes[bi].frame), content[ba..].chars().next());
                        from = ba;
                        bi += 1;
                    }
                }
            }
            out.push_str(&write(&content[from..range.end]));
        };
        if self.flavor == Flavor::Plain {
            write_between(&mut out, 0..content.len(), &str::to_owned);
        } else {
            self.marked(text, &mut out, &mut write_between);
        }
        let mut pi = pictures.partition_point(|p| p.at < content.len());
        let mut bi = boxes.partition_point(|b| b.at < content.len());
        while pi < pictures.len() || bi < boxes.len() {
            let p_at = pictures.get(pi).map(|p| p.at);
            let b_at = boxes.get(bi).map(|b| b.at);
            match (p_at, b_at) {
                (Some(pa), Some(ba)) if pa <= ba => {
                    stand(&mut out, &words(&pictures[pi].image), None);
                    pi += 1;
                }
                (_, Some(_)) => {
                    stand(&mut out, &box_words(&boxes[bi].frame), None);
                    bi += 1;
                }
                (Some(_), None) => {
                    stand(&mut out, &words(&pictures[pi].image), None);
                    pi += 1;
                }
                (None, None) => break,
            }
        }
        out
    }

    /// `text` with Markdown's marks for its styles and links, each run written by `write_between`.
    fn marked(
        &self,
        text: &Text,
        out: &mut String,
        write_between: &mut impl FnMut(&mut String, Range<usize>, &dyn Fn(&str) -> String),
    ) {
        let content = text.content();
        let runs = runs(text);
        for (n, run) in runs.iter().enumerate() {
            let opens_link = run.link.is_some() && (n == 0 || runs[n - 1].link != run.link);
            let closes_link = run.link.is_some() && runs.get(n + 1).is_none_or(|next| next.link != run.link);
            let link = run.link.map(|l| &text.links()[l]);
            let autolink = link.is_some_and(|l| content[l.range.clone()] == *l.href.as_str() && l.range == run.range);
            if autolink {
                out.push_str(&format!("<{}>", content[run.range.clone()].trim()));
                continue;
            }
            if opens_link {
                out.push('[');
            }
            let style = run.style;
            write_between(out, run.range.clone(), &|words| styled(words, style));
            if closes_link && let Some(link) = link {
                let href = link.href.as_str();
                if href.contains([' ', '(', ')']) {
                    out.push_str(&format!("](<{href}>)"));
                } else {
                    out.push_str(&format!("]({href})"));
                }
            }
        }
    }
}

/// Writes a picture's `words` into `out` where it stands, a space apart from the words before it
/// and from `next`, the character after it; nothing for a picture without words.
fn stand(out: &mut String, words: &str, next: Option<char>) {
    if words.is_empty() {
        return;
    }
    if out.chars().next_back().is_some_and(|before| !before.is_whitespace()) {
        out.push(' ');
    }
    out.push_str(words);
    if next.is_some_and(|after| !after.is_whitespace()) {
        out.push(' ');
    }
}

/// A picture as its words, never its address; nothing when it has none.
fn words(image: &Image) -> String {
    let alt = image.alt.trim();
    if alt.is_empty() { String::new() } else { format!("[Image: {alt}]") }
}

/// A stretch of text in one style, in one link or none.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Run {
    range: Range<usize>,
    style: Style,
    /// Which of the text's links it is in.
    link: Option<usize>,
}

/// `text` cut where a style or a link starts or ends, each stretch with every mark Markdown writes
/// over it (its colours and sizes are the page's look, not its words), neighbours alike joined.
fn runs(text: &Text) -> Vec<Run> {
    let content = text.content();
    let mut edges: Vec<usize> = vec![0, content.len()];
    edges.extend(text.styles().iter().flat_map(|s| [s.range.start, s.range.end]));
    edges.extend(text.links().iter().flat_map(|l| [l.range.start, l.range.end]));
    edges.sort_unstable();
    edges.dedup();
    let mut runs: Vec<Run> = Vec::new();
    for pair in edges.windows(2) {
        let range = pair[0]..pair[1];
        let covers = |over: &Range<usize>| over.start <= range.start && range.end <= over.end;
        let style = text.styles().iter().filter(|s| covers(&s.range)).fold(Style::default(), |all, s| Style {
            bold: all.bold || s.style.bold,
            italic: all.italic || s.style.italic,
            underline: all.underline || s.style.underline,
            strike: all.strike || s.style.strike,
            code: all.code || s.style.code,
            ..Style::default()
        });
        let link = text.links().iter().position(|l| covers(&l.range));
        match runs.last_mut() {
            Some(last) if last.style == style && last.link == link => last.range.end = range.end,
            _ => runs.push(Run { range, style, link }),
        }
    }
    runs
}

/// `words` behind the marks of `style`, the whitespace at either end outside them, where Markdown
/// reads marks.
fn styled(words: &str, style: Style) -> String {
    let inner = words.trim();
    if inner.is_empty() || style == (Style { underline: style.underline, ..Style::default() }) {
        return words.to_owned();
    }
    let lead = &words[..words.len() - words.trim_start().len()];
    let trail = &words[words.trim_end().len()..];
    if style.code {
        let ticks = "`".repeat(longest_run(inner, '`') + 1);
        let pad = if inner.starts_with('`') || inner.ends_with('`') { " " } else { "" };
        return format!("{lead}{ticks}{pad}{inner}{pad}{ticks}{trail}");
    }
    let marks = [(style.strike, "~~"), (style.bold, "**"), (style.italic, "*")];
    let open: String = marks.iter().filter(|(on, _)| *on).map(|(_, mark)| *mark).collect();
    let close: String = marks.iter().rev().filter(|(on, _)| *on).map(|(_, mark)| *mark).collect();
    format!("{lead}{open}{inner}{close}{trail}")
}

/// `text` with every line behind `prefix`, an empty line behind `bare`.
fn prefixed(text: &str, prefix: &str, bare: &str) -> String {
    let lines = text.lines().map(|line| if line.is_empty() { bare.to_owned() } else { format!("{prefix}{line}") });
    lines.collect::<Vec<_>>().join("\n")
}

/// The longest run of `c` in `text`.
fn longest_run(text: &str, c: char) -> usize {
    let (mut longest, mut run) = (0, 0);
    for found in text.chars() {
        run = if found == c { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}

#[cfg(test)]
mod tests;
