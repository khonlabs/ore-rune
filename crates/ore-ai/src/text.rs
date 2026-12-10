//! A model's answer, read for Ore to show or to put in a message.
//!
//! Models answer in Markdown whether asked or not. A summary is shown as Ore's own text, so its
//! few marks (headings, lists, emphasis) are read into blocks and the rest is left as written. A
//! message translated is read the same way with its lines kept, as mail has them
//! ([`Text::parse_mail`]). A message body goes into the draft as plain text, so [`tidy`] takes
//! off what wraps it.

/// An answer, in the blocks Ore shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text(Vec<Block>);

/// One block of an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// Lines of prose: run together in an answer, each a line of its own in mail.
    Paragraph(String),
    /// A line that heads what follows: "Action items:".
    Heading(String),
    /// An item of a list: numbered when the model numbered it.
    Item { number: Option<u32>, text: String },
}

impl Text {
    /// The blocks `answer` is written in, the lines of a paragraph run together.
    pub fn parse(answer: &str) -> Self {
        Self::read(answer, Lines::RunTogether)
    }

    /// The blocks a message's words are in as a model gave them back, translated: each line of a
    /// paragraph stays a line, a table's cells stand apart, and only a line marked as a heading
    /// is one. "Dear Ms Smith:" opens a letter; it heads nothing.
    pub fn parse_mail(answer: &str) -> Self {
        Self::read(answer, Lines::Kept)
    }

    fn read(answer: &str, lines: Lines) -> Self {
        let mut blocks = Vec::new();
        let mut paragraph: Vec<String> = Vec::new();
        let between = match lines {
            Lines::RunTogether => " ",
            Lines::Kept => "\n",
        };
        let flush = |paragraph: &mut Vec<String>, blocks: &mut Vec<Block>| {
            if !paragraph.is_empty() {
                blocks.push(Block::Paragraph(paragraph.join(between)));
                paragraph.clear();
            }
        };
        for line in tidy(answer).lines() {
            let line = line.trim();
            if line.is_empty() || is_rule(line) {
                flush(&mut paragraph, &mut blocks);
                continue;
            }
            let heading = match lines {
                Lines::RunTogether => heading(line),
                Lines::Kept => marked_heading(line),
            };
            if let Some((number, item)) = item(line) {
                flush(&mut paragraph, &mut blocks);
                blocks.push(Block::Item { number, text: inline(item) });
            } else if let Some(heading) = heading {
                flush(&mut paragraph, &mut blocks);
                blocks.push(Block::Heading(heading));
            } else if lines == Lines::Kept {
                // A table's cells come a tab apart.
                paragraph.push(inline(line).replace('\t', CELLS_APART));
            } else {
                paragraph.push(inline(line));
            }
        }
        flush(&mut paragraph, &mut blocks);
        Self(blocks)
    }

    pub fn blocks(&self) -> &[Block] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The answer as Markdown, as it reads into the same blocks again: what a chat goes on from,
    /// and what a model is told it said.
    pub fn markdown(&self) -> String {
        let mut written = String::new();
        let mut after_item = false;
        for block in &self.0 {
            let is_item = matches!(block, Block::Item { .. });
            if !written.is_empty() {
                // The items of a list follow each other; a blank line parts everything else.
                written.push_str(if is_item && after_item { "\n" } else { "\n\n" });
            }
            match block {
                Block::Paragraph(text) => written.push_str(text),
                // A line that heads what follows by its colon needs no mark to do so again.
                Block::Heading(text) if heading(text).is_some() => written.push_str(text),
                Block::Heading(text) => written.push_str(&format!("## {text}")),
                Block::Item { number: Some(number), text } => written.push_str(&format!("{number}. {text}")),
                Block::Item { number: None, text } => written.push_str(&format!("- {text}")),
            }
            after_item = is_item;
        }
        written
    }

    /// The answer as plain text, for the clipboard: a block to a line, list items marked.
    pub fn plain(&self) -> String {
        let lines: Vec<String> = self
            .0
            .iter()
            .map(|block| match block {
                Block::Paragraph(text) | Block::Heading(text) => text.clone(),
                Block::Item { number: Some(number), text } => format!("{number}. {text}"),
                Block::Item { number: None, text } => format!("• {text}"),
            })
            .collect();
        lines.join("\n")
    }
}

/// How the lines of a paragraph are read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lines {
    /// As prose a model wrapped: one paragraph, whatever its line breaks.
    RunTogether,
    /// As mail: each line where its writer put it.
    Kept,
}

/// What stands between the cells of a table's row, read from mail.
const CELLS_APART: &str = " · ";

/// `answer` as text for a message: without a code block, quotes or tags wrapped around it, a
/// subject line ahead of it, or the reasoning some local models write out before answering.
pub fn tidy(answer: &str) -> String {
    let mut text = answer.replace("\r\n", "\n");
    text = without_thinking(&text);
    let mut text = text.trim();
    if let Some(inner) = text.strip_prefix("```") {
        // The fence's first line may name a language.
        let inner = inner.split_once('\n').map_or("", |(_, rest)| rest);
        text = inner.trim_end().strip_suffix("```").unwrap_or(inner).trim();
    }
    for tag in ["text", "draft", "email"] {
        if let Some(inner) = text.strip_prefix(&format!("<{tag}>")).and_then(|t| t.strip_suffix(&format!("</{tag}>"))) {
            text = inner.trim();
        }
    }
    if text.len() > 1 && text.starts_with('"') && text.ends_with('"') && text.matches('"').count() == 2 {
        text = text[1..text.len() - 1].trim();
    }
    if let Some((first, rest)) = text.split_once('\n')
        && first.trim_start().to_ascii_lowercase().starts_with("subject:")
    {
        text = rest.trim_start();
    }
    text.to_owned()
}

/// `text` without a `<think>…</think>` block ahead of the answer.
fn without_thinking(text: &str) -> String {
    let trimmed = text.trim_start();
    match trimmed.strip_prefix("<think>").and_then(|rest| rest.split_once("</think>")) {
        Some((_, answer)) => answer.to_owned(),
        None => text.to_owned(),
    }
}

/// Whether `line` is a rule between parts: `---`, `***` or `___`.
fn is_rule(line: &str) -> bool {
    line.len() >= 3 && ['-', '*', '_'].iter().any(|mark| line.chars().all(|c| c == *mark))
}

/// The number, if any, and the text of a list item `line` is: `- `, `* `, `• ` or `1. `.
fn item(line: &str) -> Option<(Option<u32>, &str)> {
    for bullet in ["- ", "* ", "• ", "+ "] {
        if let Some(text) = line.strip_prefix(bullet) {
            return Some((None, text.trim()));
        }
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    let rest = &line[digits..];
    let text = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))?;
    let number = line[..digits].parse().ok()?;
    Some((Some(number), text.trim()))
}

/// What a heading `line` says: one marked as a heading, or a short line ending in a colon.
fn heading(line: &str) -> Option<String> {
    let short = line.chars().count() <= 60;
    marked_heading(line).or_else(|| (short && line.ends_with(':')).then(|| inline(line)))
}

/// What a `line` marked as a heading says: `# Heading`, or a line all in bold.
fn marked_heading(line: &str) -> Option<String> {
    if line.starts_with('#') {
        let text = line.trim_start_matches('#').trim();
        return (!text.is_empty()).then(|| inline(text));
    }
    let bare = line.trim_end_matches(':');
    let inner = bare.strip_prefix("**").and_then(|text| text.strip_suffix("**"))?;
    (!inner.contains("**")).then(|| inline(line))
}

/// `text` without the emphasis and code marks Markdown puts in a line.
fn inline(text: &str) -> String {
    let mut text = text.replace("**", "").replace("__", "");
    if text.matches('`').count().is_multiple_of(2) {
        text = text.replace('`', "");
    }
    text.trim().to_owned()
}

#[cfg(test)]
mod tests;
