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
//! A box the page draws around them doesn't hide them: a box of nothing but quotes is a quote, as
//! a page that designs its quotes draws one around them, and a box that opens with a header starts
//! the history, as Outlook draws the line over its header.
//!
//! Nothing is ever all left out: a message that is nothing but history (a forward with no word of
//! its own) shows whole.
//!
//! What is left out is kept, in the order the document has it ([`Fresh::left_out`]): a reader shows
//! the history and the signature where they were, under a toggle, as Gmail shows trimmed content.

use super::{Block, Document, Text};

/// The longest line read as the one that introduces quoted history, in characters.
const MAX_INTRODUCTION: usize = 300;

/// The lines a mail program writes to start the message passed on or answered under its own.
const MARKERS: [&str; 3] = ["original message", "forwarded message", "begin forwarded message:"];

/// The most lines, characters a line and words a line a sign-off under quoted history has.
const SIGN_OFF: (usize, usize, usize) = (2, 40, 4);

/// What a message says itself: the blocks of its document from the top, the last of them cut
/// short where history or a signature starts within it, and the sign-off under the history. What
/// it leaves out between them is kept in [`Fresh::left_out`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fresh<'a> {
    /// The blocks kept whole.
    whole: &'a [Block],
    /// The block after them, cut short.
    cut: Option<Block>,
    /// What is left out between what is kept and the sign-off.
    left_out: LeftOut<'a>,
    /// The sign-off that closes the message under the history it quotes, after the room above it.
    close: &'a [Block],
}

/// The part of a document [`fresh`] leaves out, in the document's order: the history a reply
/// quotes and the signature.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct LeftOut<'a> {
    /// The blank paragraphs and lines across the page between what is kept and the block cut.
    before: &'a [Block],
    /// The rest of the block cut short, from the line the cut starts.
    rest: Option<Block>,
    /// The blocks after it, up to the sign-off.
    after: &'a [Block],
}

impl<'a> Fresh<'a> {
    /// Everything `document` says: nothing left out.
    fn whole(document: &'a Document) -> Self {
        Self { whole: &document.blocks, cut: None, left_out: LeftOut::default(), close: &[] }
    }

    /// Its blocks, top to bottom: what it says [`before`](Self::before) what is left out, and
    /// [`after`](Self::after) it.
    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.before().chain(self.after())
    }

    /// What it says above what is left out: the blocks kept whole, and the start of the one cut.
    pub fn before(&self) -> impl Iterator<Item = &Block> {
        self.whole.iter().chain(&self.cut)
    }

    /// What is left out, where the document has it: the history it quotes and its signature,
    /// from their first line that says anything. Nothing when nothing is.
    pub fn left_out(&self) -> impl Iterator<Item = &Block> {
        let LeftOut { before, rest, after } = &self.left_out;
        before.iter().chain(rest).chain(*after).skip_while(|block| is_blank(block))
    }

    /// What it says under what is left out: the sign-off under the history, with the room above
    /// it. Nothing when there is none.
    pub fn after(&self) -> impl Iterator<Item = &Block> {
        self.close.iter()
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
        self.left_out().next().is_some()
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
    let fresh = if end == Cut::whole(blocks.len()) {
        Fresh { whole: trimmed_end(blocks, true), cut: None, left_out: LeftOut::default(), close: &[] }
    } else {
        trimmed(blocks, end, close)
    };
    if fresh.blocks().all(is_blank) { Fresh::whole(document) } else { fresh }
}

/// `blocks` without what `end` leaves out, up to the sign-off at block `close` where there is one.
fn trimmed(blocks: &[Block], end: Cut, close: Option<usize>) -> Fresh<'_> {
    let (cut, rest) = end.split(blocks).map_or((None, None), |(kept, rest)| (kept, Some(rest)));
    let whole = trimmed_end(&blocks[..end.block], cut.is_none());
    // The sign-off keeps the room above it, which sets it apart from what is kept.
    let (closes, close) = match close {
        Some(n) => {
            let room = n.checked_sub(1).filter(|&above| matches!(blocks[above], Block::Space(_))).unwrap_or(n);
            (room, &blocks[room..=n])
        }
        None => (blocks.len(), &[][..]),
    };
    let resumes = end.block + usize::from(rest.is_some());
    let left_out =
        LeftOut { before: &blocks[whole.len()..end.block], rest, after: trimmed_end(&blocks[resumes..closes], true) };
    Fresh { whole, cut, left_out, close }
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

    /// The block the cut falls within, split there: its start, kept when it says anything, and
    /// the rest. `None` when the cut falls between blocks.
    fn split(self, blocks: &[Block]) -> Option<(Option<Block>, Block)> {
        match blocks.get(self.block) {
            Some(Block::Paragraph(text)) if self.at > 0 => {
                let kept = Some(Block::Paragraph(text.before(self.at))).filter(|block| !is_blank(block));
                Some((kept, Block::Paragraph(text.after(self.at))))
            }
            _ => None,
        }
    }
}

/// Where the history under what the sender wrote starts, and the sign-off under it they wrote
/// besides: the earliest of a mail program's header over the message it answers, and the quotes
/// that end the document with the line before them.
fn history(blocks: &[Block]) -> Option<(Cut, Option<usize>)> {
    let header = blocks.iter().enumerate().find_map(|(n, block)| {
        let at = header_in(block)?;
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

/// Where a header over another message starts in `block`: in a paragraph's text, or before a box
/// that opens with one.
fn header_in(block: &Block) -> Option<usize> {
    match block {
        Block::Paragraph(text) => header_start(text.content()),
        Block::Frame(frame) => {
            frame.blocks.iter().find(|block| !is_blank(block)).and_then(header_in).filter(|&at| at == 0)
        }
        _ => None,
    }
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
    while start > 0 && (is_quote(&blocks[start - 1]) || is_blank(&blocks[start - 1])) {
        start -= 1;
    }
    if !blocks[start..last].iter().any(is_quote) {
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
    let run = blocks.iter().rposition(|block| !is_quote(block) && !is_blank(block)).map_or(0, |n| n + 1);
    blocks[run..].iter().any(is_quote) && !blocks[..run].iter().any(is_quote)
}

/// Whether `block` quotes: a quote, or a box the page drew around nothing but quotes.
fn is_quote(block: &Block) -> bool {
    match block {
        Block::Quote(_) => true,
        Block::Frame(frame) => {
            let mut says = frame.blocks.iter().filter(|block| !is_blank(block)).peekable();
            says.peek().is_some() && says.all(is_quote)
        }
        _ => false,
    }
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
    /// styles, links, pictures, boxes and unbroken runs cut there too.
    fn before(&self, at: usize) -> Text {
        let end = self.content[..at.min(self.content.len())].trim_end().len();
        let styles = self.styles.iter().map(|s| super::Styled { range: s.range.start..s.range.end.min(end), ..*s });
        let links = self.links.iter().filter(|link| link.range.end <= end).cloned();
        let pictures = self
            .pictures
            .iter()
            .filter(|picture| picture.at < at)
            .map(|picture| super::TextPicture { at: picture.at.min(end), image: picture.image.clone() });
        let boxes = self
            .boxes
            .iter()
            .filter(|b| b.at < at)
            .map(|b| super::TextBox { at: b.at.min(end), frame: b.frame.clone() });
        let unbroken = self.unbroken.iter().map(|run| run.start..run.end.min(end));
        Text::new(self.content[..end].to_owned(), styles.collect(), links.collect())
            .with_pictures(pictures.collect())
            .with_boxes(boxes.collect())
            .with_unbroken(unbroken.collect())
    }

    /// The text from byte `at`, a character's start: its styles and unbroken runs from there, and
    /// the links that start and the pictures and boxes that stand there or after.
    fn after(&self, at: usize) -> Text {
        let at = at.min(self.content.len());
        let moved = |range: &std::ops::Range<usize>| range.start.saturating_sub(at)..range.end.saturating_sub(at);
        let styles = self.styles.iter().map(|s| super::Styled { range: moved(&s.range), ..*s });
        let links = self
            .links
            .iter()
            .filter(|link| link.range.start >= at)
            .map(|link| super::LinkSpan { range: moved(&link.range), href: link.href.clone() });
        let pictures = self
            .pictures
            .iter()
            .filter(|picture| picture.at >= at)
            .map(|picture| super::TextPicture { at: picture.at - at, image: picture.image.clone() });
        let boxes =
            self.boxes.iter().filter(|b| b.at >= at).map(|b| super::TextBox { at: b.at - at, frame: b.frame.clone() });
        let unbroken = self.unbroken.iter().map(moved);
        Text::new(self.content[at..].to_owned(), styles.collect(), links.collect())
            .with_pictures(pictures.collect())
            .with_boxes(boxes.collect())
            .with_unbroken(unbroken.collect())
    }
}

#[cfg(test)]
mod tests;
