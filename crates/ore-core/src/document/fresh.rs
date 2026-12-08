//! What a message says itself: its document without the history a reply quotes under it, nor the
//! signature it closes with ([`fresh`]). The chat view shows a message this way, and both views
//! copy it this way.
//!
//! History is what follows the last thing the sender wrote: a run of quotes at the end, with the
//! line that introduces them ("On Mon, 7 Dec 2026, Ploy wrote:"), or everything from a header
//! Outlook writes over the message it answers or passes on ("From: … Sent: …", "-----Original
//! Message-----", "---------- Forwarded message ---------"). A sign-off of a few words under the
//! quotes ("Ploy", "Thanks,\nNok") stays, below what the sender wrote. Quotes between what the
//! sender wrote stay: they are what each answer answers. The signature is what follows its delimiter, a line
//! of "-- ", or a last line such as "Sent from my iPhone".
//!
//! Nothing is ever all left out: a message that is nothing but history (a forward with no word of
//! its own) shows whole.

use super::{Block, Document, Text};

/// The longest line read as the one that introduces quoted history, in characters.
const MAX_INTRODUCTION: usize = 300;

/// The lines a mail program writes to start the message passed on or answered under its own.
const MARKERS: [&str; 3] = ["original message", "forwarded message", "begin forwarded message:"];

/// The most lines, characters a line and words a line a sign-off under quoted history has.
const SIGN_OFF: (usize, usize, usize) = (2, 40, 4);

/// What a message says itself: the blocks of its document from the top, the last of them cut
/// short where history or a signature starts within it, and the sign-off under the history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fresh<'a> {
    /// The blocks kept whole.
    whole: &'a [Block],
    /// The block after them, cut short.
    cut: Option<Block>,
    /// The sign-off that closes the message under the history it quotes, after the room above it.
    close: &'a [Block],
    /// Whether anything was left out.
    trimmed: bool,
}

impl<'a> Fresh<'a> {
    /// Everything `document` says: nothing left out.
    fn whole(document: &'a Document) -> Self {
        Self { whole: &document.blocks, cut: None, close: &[], trimmed: false }
    }

    /// Its blocks, top to bottom.
    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.whole.iter().chain(&self.cut).chain(self.close)
    }

    /// How many blocks it has.
    pub fn len(&self) -> usize {
        self.whole.len() + usize::from(self.cut.is_some()) + self.close.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether anything of the document was left out: history, or a signature.
    pub fn is_trimmed(&self) -> bool {
        self.trimmed
    }

    /// How many of its blocks show while it is brief: those that start within `budget` characters
    /// of text, and always the first. `None` when every block does.
    pub fn brief(&self, budget: usize) -> Option<usize> {
        let mut read = 0;
        for (shown, block) in self.blocks().enumerate() {
            if shown > 0 && read >= budget {
                return Some(shown);
            }
            read += characters(block);
        }
        None
    }
}

/// What `document` says itself: see the [module](self).
pub fn fresh(document: &Document) -> Fresh<'_> {
    let blocks = &document.blocks;
    let (mut end, close) = history(blocks).unwrap_or((Cut::whole(blocks.len()), None));
    if let Some(signature) = signature(blocks, end) {
        end = signature;
    }
    let (whole, cut) = end.apply(blocks);
    // The sign-off keeps the room above it, which sets it apart from what is kept.
    let close = close.map_or(&[][..], |n| {
        let room = n.checked_sub(1).filter(|&above| matches!(blocks[above], Block::Space(_)));
        &blocks[room.unwrap_or(n)..=n]
    });
    let trimmed = end != Cut::whole(blocks.len());
    let fresh = Fresh { whole: trimmed_end(whole, cut.is_none()), cut, close, trimmed };
    if fresh.blocks().all(is_blank) { Fresh::whole(document) } else { fresh }
}

/// Where what is left out starts: before block `block`, or `at` bytes into its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Cut {
    block: usize,
    /// Where in the block's text, a line's start; 0 leaves the block out.
    at: usize,
}

impl Cut {
    /// Before block `block`.
    fn whole(block: usize) -> Self {
        Self { block, at: 0 }
    }

    /// The blocks before the cut, and the cut block's start, when the cut falls within one.
    fn apply(self, blocks: &[Block]) -> (&[Block], Option<Block>) {
        let whole = &blocks[..self.block.min(blocks.len())];
        let cut = match blocks.get(self.block) {
            Some(Block::Paragraph(text)) if self.at > 0 => {
                Some(Block::Paragraph(text.before(self.at))).filter(|block| !is_blank(block))
            }
            _ => None,
        };
        (whole, cut)
    }
}

/// Where the history under what the sender wrote starts, and the sign-off under it they wrote
/// besides: the earliest of a mail program's header over the message it answers, and the quotes
/// that end the document with the line before them.
fn history(blocks: &[Block]) -> Option<(Cut, Option<usize>)> {
    let header = blocks.iter().enumerate().find_map(|(n, block)| {
        let Block::Paragraph(text) = block else { return None };
        let at = header_start(text.content())?;
        // A line drawn over the header goes with it.
        let block = if at == 0 { before_rules(blocks, n) } else { n };
        Some(Cut { block, at: if block == n { at } else { 0 } })
    });
    match (header, quotes_at_end(blocks)) {
        (Some(header), Some((quotes, _))) if header < quotes => Some((header, None)),
        (_, Some(quotes)) => Some(quotes),
        (header, None) => header.map(|header| (header, None)),
    }
}

/// The first block of the run of lines across the page and blank paragraphs that ends right
/// before block `n`, or `n`.
fn before_rules(blocks: &[Block], n: usize) -> usize {
    let mut start = n;
    while start > 0 && (matches!(blocks[start - 1], Block::Rule) || is_blank(&blocks[start - 1])) {
        start -= 1;
    }
    start
}

/// Where a header over another message starts in `content`, at a line's start: a marker line
/// ("-----Original Message-----"), or "From:" with "Sent:" or "Date:" on a line after it.
fn header_start(content: &str) -> Option<usize> {
    let lines: Vec<(usize, &str)> = lines(content).collect();
    let last_dated = lines.iter().rposition(|(_, line)| line.starts_with("Sent:") || line.starts_with("Date:"));
    lines.iter().enumerate().find_map(|(n, &(at, line))| {
        let line = line.trim();
        if line.len() <= MAX_INTRODUCTION {
            let marker = line.trim_matches(|c: char| c == '-' || c.is_whitespace()).to_lowercase();
            if MARKERS.contains(&marker.as_str()) {
                return Some(at);
            }
        }
        (line.starts_with("From:") && last_dated.is_some_and(|dated| dated > n)).then_some(at)
    })
}

/// Where the quotes that end `blocks` start, with the line that introduces them, and the sign-off
/// under them: none when the document doesn't end in a quote, or in one and a sign-off.
fn quotes_at_end(blocks: &[Block]) -> Option<(Cut, Option<usize>)> {
    let mut start = blocks.len();
    while start > 0 && is_blank(&blocks[start - 1]) {
        start -= 1;
    }
    // A sign-off after quotes that answer nothing above them: answers between quotes are what
    // they answer, however short.
    let close = start.checked_sub(1).filter(|&n| is_sign_off(&blocks[n]) && only_quotes_end(&blocks[..n]));
    if let Some(n) = close {
        start = n;
        while start > 0 && is_blank(&blocks[start - 1]) {
            start -= 1;
        }
    }
    let last = start;
    while start > 0 && (matches!(blocks[start - 1], Block::Quote(_)) || is_blank(&blocks[start - 1])) {
        start -= 1;
    }
    if !blocks[start..last].iter().any(|block| matches!(block, Block::Quote(_))) {
        return None;
    }
    let Some(Block::Paragraph(text)) = start.checked_sub(1).map(|n| &blocks[n]) else {
        return Some((Cut::whole(start), close));
    };
    let cut = match introduction(text.content()) {
        Some(at) => Cut { block: start - 1, at },
        None => Cut::whole(start),
    };
    Some((cut, close))
}

/// Whether `blocks` end in quotes, and quote nothing before them.
fn only_quotes_end(blocks: &[Block]) -> bool {
    let is_quote = |block: &Block| matches!(block, Block::Quote(_));
    let run = blocks.iter().rposition(|block| !is_quote(block) && !is_blank(block)).map_or(0, |n| n + 1);
    blocks[run..].iter().any(is_quote) && !blocks[..run].iter().any(is_quote)
}

/// Whether `block` reads as a sign-off: a paragraph of a line or two of a few words, the last
/// not a sentence or a question ("Ploy", "Thanks,\nNok").
fn is_sign_off(block: &Block) -> bool {
    let Block::Paragraph(text) = block else { return false };
    let content = text.content().trim();
    let (most_lines, most_characters, most_words) = SIGN_OFF;
    let lines: Vec<&str> = content.lines().map(str::trim).collect();
    !content.is_empty()
        && lines.len() <= most_lines
        && lines
            .iter()
            .all(|line| line.chars().count() <= most_characters && line.split_whitespace().count() <= most_words)
        && !content.ends_with(['.', '?', '!', ':', '。', '？', '！', '：'])
}

/// Where the line that introduces a quote under `content` starts, when its last lines are one: a
/// short line ending in a colon, as "On Mon, 7 Dec 2026, Ploy wrote:" is, or "On …" broken over
/// two lines.
fn introduction(content: &str) -> Option<usize> {
    let lines: Vec<(usize, &str)> = lines(content).collect();
    let &(at, last) = lines.last()?;
    let last = last.trim();
    let introduces = (last.ends_with(':') || last.ends_with('：')) && last.chars().count() <= MAX_INTRODUCTION;
    if !introduces {
        return None;
    }
    match lines.len().checked_sub(2).map(|n| lines[n]) {
        Some((before, line)) if !last.starts_with("On ") && line.trim_start().starts_with("On ") => Some(before),
        _ => Some(at),
    }
}

/// Where the signature starts in what is kept before `end`: the line after which the last
/// delimiter ("-- ") puts it, or a last paragraph a phone writes ("Sent from my iPhone").
fn signature(blocks: &[Block], end: Cut) -> Option<Cut> {
    let kept = |n: usize| if n == end.block { end.at } else { usize::MAX };
    let delimiter = (0..=end.block.min(blocks.len().saturating_sub(1))).rev().find_map(|n| {
        let Block::Paragraph(text) = blocks.get(n)? else { return None };
        let content = text.content();
        lines(content)
            .filter(|&(at, line)| at < kept(n).min(content.len()) && line.trim_end() == "--")
            .last()
            .map(|(at, _)| Cut { block: n, at })
    });
    delimiter.or_else(|| {
        let mut last = end.block.min(blocks.len());
        while last > 0 && is_blank(&blocks[last - 1]) {
            last -= 1;
        }
        let Block::Paragraph(text) = blocks.get(last.checked_sub(1)?)? else { return None };
        let line = text.content().trim();
        let phone = ["Sent from my ", "Get Outlook for "].iter().any(|start| line.starts_with(start));
        (phone && !line.contains('\n') && end.at == 0).then(|| Cut::whole(last - 1))
    })
}

/// `blocks` without the blank paragraphs and lines across the page that end them, when nothing
/// follows them (`at_end`).
fn trimmed_end(blocks: &[Block], at_end: bool) -> &[Block] {
    let mut end = blocks.len();
    while at_end && end > 0 && (is_blank(&blocks[end - 1]) || matches!(blocks[end - 1], Block::Rule)) {
        end -= 1;
    }
    &blocks[..end]
}

/// Each line of `content` with where it starts.
fn lines(content: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    content.split('\n').map(move |line| {
        let start = at;
        at += line.len() + 1;
        (start, line)
    })
}

/// Whether `block` says nothing: room between blocks, or a paragraph of whitespace.
fn is_blank(block: &Block) -> bool {
    match block {
        Block::Space(_) => true,
        Block::Paragraph(text) => text.content().trim().is_empty(),
        _ => false,
    }
}

/// How many characters of text `block` holds, inside it included.
fn characters(block: &Block) -> usize {
    let mut count = 0;
    super::visit(std::slice::from_ref(block), &mut |block| {
        count += match block {
            Block::Paragraph(text) | Block::Preformatted(text) => text.content().chars().count(),
            Block::Heading(heading) => heading.text.content().chars().count(),
            _ => 0,
        };
    });
    count
}

impl Text {
    /// The text up to byte `at`, a character's start, without the whitespace that ends it: its
    /// styles and links cut there too.
    fn before(&self, at: usize) -> Text {
        let end = self.content[..at.min(self.content.len())].trim_end().len();
        let styles = self.styles.iter().map(|s| super::Styled { range: s.range.start..s.range.end.min(end), ..*s });
        let links = self.links.iter().filter(|link| link.range.end <= end).cloned();
        Text::new(self.content[..end].to_owned(), styles.collect(), links.collect())
    }
}

#[cfg(test)]
mod tests;
