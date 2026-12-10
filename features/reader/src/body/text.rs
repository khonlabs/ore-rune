//! A block of text as the page set it: each run in its own colour, size, case, spacing and
//! emphasis, and what it leaves unset in the reader's type and ink; the pictures standing among its
//! words. Its lines are tall enough for its largest run.

use std::borrow::Cow;
use std::ops::Range;

use ore_core::document::{Atom, Block, Case, Heading, Href, Text, TextPicture, TextSize, Tracking};
use ore_ui::prose::TextScale;
use ore_ui::{space, widgets};
use rune::{El, Link, LinkPaint, Span, SpanStyle, TextCase, TextStyle, Tx, rich};

use super::pictures::Standing;
use super::{Page, Setting, align, paint};
use crate::{ReaderHost, links};

/// The largest text is set, however large a page asks for it: a headline's size, not a glyph
/// that covers the pane.
const LARGEST: f32 = 120.0;

impl<H: ReaderHost> Page<'_, H> {
    /// `text` in `style` where the page left it unset, with its links and the pictures standing
    /// among its words, its lines breaking nowhere inside a run its page keeps on one line. A link
    /// reads as the text around it, underlined unless the page took the line away; pressing it goes
    /// through [`links::press`].
    pub(super) fn text(&self, text: &Text, style: TextStyle, setting: Setting) -> El {
        let c = &self.k.c;
        let ink = setting.ink;
        let style = if setting.strong { TextStyle { weight: ore_ui::prose::BOLD, ..style } } else { style };
        let reading = ore_ui::prose::body(self.k, self.scale).size;
        let size_of = |size: TextSize| sized(size, reading, self.scale);
        let block = lines(text, style, reading, self.scale);
        // Every run says its size when the block's isn't the reader's, so text the page left
        // unset stays at the reader's.
        let resized = block.size != style.size;
        let mut spans = Vec::with_capacity(text.styles().len() * 2 + text.links().len() + 1);
        let mut strikes = Vec::new();
        let mut cases = Vec::new();
        let mut letters = Vec::new();
        let mut at = 0;
        for styled in text.styles() {
            let (range, run) = (&styled.range, styled.style);
            if resized && range.start > at {
                spans.push(Span::new(at, range.start).size(style.size));
            }
            at = at.max(range.end);
            let mut span = Span::new(range.start, range.end);
            match run.size {
                Some(size) => span = span.size(size_of(size)),
                None if resized => span = span.size(style.size),
                None => {}
            }
            let color = run.color.map(paint);
            if let Some(color) = color {
                span = span.color(color);
            }
            if run.bold {
                span = span.bold();
            }
            if run.italic {
                span = span.italic();
            }
            if run.underline {
                span = span.underline(color.unwrap_or(ink));
            }
            if run.code {
                span = span.mono().bg(c.surface_weak, space::XS / 2.0);
            }
            if let Some(background) = run.background {
                span = span.bg(paint(background), 0.0);
            }
            if run.strike {
                strikes.push((range.start, range.end, None));
            }
            if let Some(case) = run.case {
                let case = match case {
                    Case::Upper => TextCase::Uppercase,
                    Case::Lower => TextCase::Lowercase,
                };
                cases.push((range.clone(), case));
            }
            if let Some(tracking) = run.tracking {
                let drawn = run.size.map_or(style.size, size_of);
                letters
                    .push(SpanStyle::new(range.start, range.end).letter_spacing(spaced(tracking, drawn, self.scale)));
            }
            spans.push(span);
        }
        if resized && at < text.content().len() {
            spans.push(Span::new(at, text.content().len()).size(style.size));
        }
        let unlined = |link: &std::ops::Range<usize>| {
            text.styles()
                .iter()
                .any(|styled| styled.style.unlined && styled.range.start < link.end && link.start < styled.range.end)
        };
        spans.extend(
            text.links()
                .iter()
                .filter(|link| !unlined(&link.range))
                .map(|link| Span::new(link.range.start, link.range.end).underline(c.border_strong)),
        );

        let mut element = widgets::selectable(self.k, rich(text.content().to_owned(), spans))
            .font(block)
            .color(ink)
            .align(align(setting.alignment.side))
            .copy_breaks(2, 2)
            .strikes(strikes)
            .text_case_ranges(cases)
            .span_styles(letters)
            .no_wrap_ranges(text.unbroken().iter().cloned());
        for picture in text.pictures() {
            if let Some((room, standing)) = self.in_line(&picture.image, setting) {
                element = element.inline(picture.at, room, standing);
            }
        }
        if text.links().is_empty() {
            return element;
        }
        for link in text.links() {
            let href = link.href.as_str();
            element = element
                .link(Link::new(link.range.clone(), href).href(href).help(href).hover(LinkPaint::new().underline(ink)));
        }
        let (message, window) = (self.message, self.window);
        // Each link's id is its address, which reads back as the same link.
        element.on_link(move |host: &mut H, id: &str, tx: &mut Tx| {
            if let Some(href) = Href::parse(id) {
                links::press(host, message, window, &href, tx);
            }
        })
    }
}

impl<H: ReaderHost> Page<'_, H> {
    /// `block`, or, where a picture among its words is too wide to stand in their line, the words
    /// before it, the picture in a row of its own, and the words after it: as a browser sets a
    /// picture wider than its line on a line of its own, never wider than its room.
    pub(super) fn apart<'b>(&self, block: &'b Block, setting: Setting) -> Vec<Cow<'b, Block>> {
        let text = match block {
            Block::Paragraph(text) | Block::Heading(Heading { text, .. }) => text,
            _ => return vec![Cow::Borrowed(block)],
        };
        let (wide, standing): (Vec<&TextPicture>, Vec<&TextPicture>) =
            text.pictures().iter().partition(|picture| self.standing(&picture.image, setting) == Standing::Apart);
        if wide.is_empty() {
            return vec![Cow::Borrowed(block)];
        }
        let text = text.clone().with_pictures(standing.into_iter().cloned().collect());
        let words = |range: Range<usize>| {
            let words = text.slice(range);
            let shows = !words.content().trim().is_empty() || !words.pictures().is_empty();
            let block = match block {
                Block::Heading(heading) => Block::Heading(Heading { level: heading.level, text: words }),
                _ => Block::Paragraph(words),
            };
            shows.then_some(Cow::Owned(block))
        };
        let mut blocks = Vec::with_capacity(2 * wide.len() + 1);
        let mut from = 0;
        for picture in wide {
            blocks.extend(words(from..picture.at));
            blocks.push(Cow::Owned(Block::Inline(vec![Atom::Image(picture.image.clone())])));
            from = picture.at;
        }
        blocks.extend(words(from..text.content().len()));
        blocks
    }
}

/// How large a run set at `size` is drawn: pixels at the size the person reads at, a share of
/// the reader's own `reading` size as that share; never larger than [`LARGEST`].
fn sized(size: TextSize, reading: f32, scale: TextScale) -> f32 {
    let points = match size {
        TextSize::Px(px) => scale.length(px.get()),
        TextSize::Relative(_) => size.resolve(reading),
    };
    points.min(scale.length(LARGEST))
}

/// How far apart `tracking` sets the letters of a run drawn `size` points large, at the size the
/// person reads at.
fn spaced(tracking: Tracking, size: f32, scale: TextScale) -> f32 {
    match tracking {
        Tracking::Px(_) => scale.length(tracking.resolve(size)),
        Tracking::Em(_) => tracking.resolve(size),
    }
}

/// The style `text`'s block is set in: as large as its largest run, `style`'s where a run says
/// nothing, and its lines as tall as the page set them, or as `style`'s are for that size.
fn lines(text: &Text, style: TextStyle, reading: f32, scale: TextScale) -> TextStyle {
    let content = text.content().len();
    // Whether every character has a size of the page's, so the reader's is in none of them.
    let mut covered = 0;
    let mut largest: Option<f32> = None;
    for styled in text.styles() {
        if let Some(size) = styled.style.size {
            largest = Some(largest.unwrap_or(0.0).max(sized(size, reading, scale)));
            if styled.range.start <= covered {
                covered = covered.max(styled.range.end);
            }
        }
    }
    let size = match largest {
        Some(largest) if covered >= content => largest,
        Some(largest) => largest.max(style.size),
        None => style.size,
    };
    let declared = text
        .styles()
        .iter()
        .filter_map(|styled| {
            let run = styled.style.size.map_or(style.size, |size| sized(size, reading, scale));
            styled.style.line.map(|line| match line {
                ore_core::document::LineHeight::Px(px) => scale.length(px.get()),
                line => line.resolve(run),
            })
        })
        .reduce(f32::max);
    let line_height = match declared {
        Some(line) => line.round().max(1.0),
        None if size == style.size => style.line_height,
        None => (size * style.line_height / style.size).round(),
    };
    TextStyle { size, line_height, ..style }
}
