//! Plain text as a [`Document`]: paragraphs between its blank lines, a paragraph's room apart, its
//! lines kept as written, its `>` lines as quotes inside one another, and its web addresses as
//! links.

use ore_core::document::{Block, Document, Href, LinkSpan, Space, Text, web_addresses};

use super::MAX_NESTING;
use super::flow::tab;

pub(crate) fn document(text: &str) -> Document {
    // The blocks of the document and of each quote open in it, outermost first.
    let mut levels: Vec<Vec<Block>> = vec![Vec::new()];
    let mut paragraph: Vec<&str> = Vec::new();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let (depth, content) = quoted(line);
        let blank = content.trim().is_empty();
        if blank || depth + 1 != levels.len() {
            add_paragraph(&mut levels, &mut paragraph);
        }
        while levels.len() > depth + 1 {
            close_quote(&mut levels);
        }
        while levels.len() < depth + 1 {
            levels.push(Vec::new());
        }
        if !blank {
            paragraph.push(content);
        }
    }
    add_paragraph(&mut levels, &mut paragraph);
    while levels.len() > 1 {
        close_quote(&mut levels);
    }
    Document::new(levels.pop().unwrap_or_default(), Vec::new())
}

/// How many quotes deep a line is (at most [`MAX_NESTING`]) and its text after the marks: `>`
/// each, a space after one optional, as in `> > text` and `>>text`.
fn quoted(line: &str) -> (usize, &str) {
    let mut depth = 0;
    let mut rest = line;
    while let Some(inner) = rest.strip_prefix('>') {
        depth += 1;
        rest = inner.strip_prefix(' ').unwrap_or(inner);
    }
    (depth.min(MAX_NESTING), rest)
}

/// Adds the lines gathered so far to the innermost level as a paragraph.
fn add_paragraph(levels: &mut [Vec<Block>], lines: &mut Vec<&str>) {
    if lines.is_empty() {
        return;
    }
    let mut content = String::new();
    for (place, line) in lines.drain(..).enumerate() {
        if place > 0 {
            content.push('\n');
        }
        for (place, part) in line.split('\t').enumerate() {
            if place > 0 {
                content.push_str(tab(&content));
            }
            content.push_str(part);
        }
    }
    let links = web_addresses(&content)
        .filter_map(|range| Some(LinkSpan { href: Href::parse(&content[range.clone()])?, range }))
        .collect();
    if let Some(level) = levels.last_mut() {
        add(level, Block::Paragraph(Text::new(content, Vec::new(), links)));
    }
}

/// Closes the innermost quote into the level around it.
fn close_quote(levels: &mut Vec<Vec<Block>>) {
    let Some(blocks) = levels.pop() else { return };
    if let Some(outer) = levels.last_mut()
        && !blocks.is_empty()
    {
        add(outer, Block::quote(blocks));
    }
}

/// Adds `block` to `level`, a paragraph's room after the one before it.
fn add(level: &mut Vec<Block>, block: Block) {
    if !level.is_empty() {
        level.push(Block::Space(Space::PARAGRAPH));
    }
    level.push(block);
}

#[cfg(test)]
mod tests;
