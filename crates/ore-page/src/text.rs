//! A block of text as the page set it: each run in its own colour, size, case, spacing and
//! emphasis, and what it leaves unset in the reader's type and ink; the pictures standing among its
//! words. Its lines are tall enough for its largest run.

use std::borrow::Cow;
use std::ops::Range;

use ore_core::document::{
    Atom, Block, Case, Frame, Heading, Href, Length, Px, Text, TextBox, TextPicture, TextSize, Tracking, VerticalAlign,
};
use ore_ui::prose::TextScale;
use ore_ui::{prose, space, widgets};
use rune::text::measure_styled;
use rune::{El, InlineAlign, InlineBox, Link, LinkPaint, Span, SpanStyle, TextCase, TextStyle, Tx, el, rich};

use super::boxes::{margin, taken_across, taken_down};
use super::pictures::{NARROWEST_LINE, Standing};
use super::{Page, Setting, align, paint};
use crate::Source;

/// The largest text is set, however large a page asks for it: a headline's size, not a glyph
/// that covers the pane.
const LARGEST: f32 = 120.0;

/// Shaped spans, tracking styles, case transforms and resolved block font for a [`Text`].
pub(super) struct PreparedText {
    pub block: TextStyle,
    pub spans: Vec<Span>,
    pub strikes: Vec<(usize, usize, Option<rune::Color>)>,
    pub cases: Vec<(Range<usize>, TextCase)>,
    pub letters: Vec<SpanStyle>,
}

impl<H: 'static, S: Source<H>> Page<'_, H, S> {
    /// Resolves `text`'s spans, case ranges, letter spacing and line metrics in `style`, shared by
    /// both rendering ([`Self::text`]) and intrinsic table measurement.
    pub(super) fn prepare_text(&self, text: &Text, style: TextStyle, ink: rune::Color) -> PreparedText {
        let c = &self.k.c;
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
        PreparedText { block, spans, strikes, cases, letters }
    }

    /// `text` in `style` where the page left it unset, with its links and the pictures standing
    /// among its words, its lines breaking nowhere inside a run its page keeps on one line. A link
    /// reads as the text around it, underlined unless the page took the line away; pressing it goes
    /// through [`Source::follow`] where the page [follows links](Source::follows_links).
    pub(super) fn text(&self, text: &Text, style: TextStyle, setting: Setting) -> El {
        let ink = setting.ink;
        let PreparedText { block, spans, strikes, cases, letters } = self.prepare_text(text, style, ink);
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
        for boxed in text.boxes() {
            if let Some((room, standing)) = self.in_line_box(&boxed.frame, setting) {
                element = element.inline(boxed.at, room, standing);
            }
        }
        if text.links().is_empty() || !self.source.follows_links() {
            return element;
        }
        for link in text.links() {
            let href = link.href.as_str();
            element = element
                .link(Link::new(link.range.clone(), href).href(href).help(href).hover(LinkPaint::new().underline(ink)));
        }
        let (source, window) = (self.source, self.window);
        // Each link's id is its address, which reads back as the same link.
        element.on_link(move |host: &mut H, id: &str, tx: &mut Tx| {
            if let Some(href) = Href::parse(id) {
                source.follow(host, window, &href, tx);
            }
        })
    }
}

impl<H: 'static, S: Source<H>> Page<'_, H, S> {
    /// `[width, height]` in points of an inline `frame` (`TextBox`) including its padding, border
    /// and horizontal margins, or `None` when empty and unpainted.
    pub(super) fn inline_box_size(&self, frame: &Frame, setting: Setting) -> Option<[f32; 2]> {
        let look = &frame.look;
        let inner_setting = setting.within(look);
        let style = prose::body(self.k, self.scale);
        let (in_w, in_h) = match frame.blocks.as_slice() {
            [Block::Paragraph(inner)] => {
                let PreparedText { block, spans, cases, letters, .. } =
                    self.prepare_text(inner, style, inner_setting.ink);
                let mut content = inner.content().to_owned();
                for (range, case) in &cases {
                    if let Some(slice) = content.get_mut(range.clone()) {
                        match case {
                            TextCase::Uppercase => slice.make_ascii_uppercase(),
                            TextCase::Lowercase => slice.make_ascii_lowercase(),
                        }
                    }
                }
                let (w, h) =
                    measure_styled(&content, &spans, &letters, block, None, rune::text::RichLayoutOptions::default());
                (w, h.max(block.line_height))
            }
            [] if look.paints() || look.height.is_some() => (0.0, 0.0),
            _ => return None,
        };
        let across = taken_across(look);
        let down = taken_down(look);
        let mut box_w = in_w + across;
        if let Some(Length::Px(px)) = look.width {
            box_w = px.get();
        }
        if let Some(Length::Px(most)) = look.max_width {
            box_w = box_w.min(most.get());
        }
        if let Some(least) = look.min_width {
            box_w = box_w.max(least.get());
        }
        let box_h = (in_h + down).max(look.height.map_or(0.0, Px::get));
        let total_w = box_w + margin(look.margin_left) + margin(look.margin_right);
        Some([total_w, box_h])
    }

    /// `frame` as a Rune [`InlineBox`] slot and rendered child element for [`El::inline`].
    fn in_line_box(&self, frame: &Frame, setting: Setting) -> Option<(InlineBox, El)> {
        let [total_w, total_h] = self.inline_box_size(frame, setting)?;
        if total_w > setting.room.unwrap_or(NARROWEST_LINE) {
            return None;
        }
        let ml = margin(frame.look.margin_left);
        let mr = margin(frame.look.margin_right);
        let inner = self.framed(frame, setting, false).w_full().h_full();
        let child = if ml > 0.0 || mr > 0.0 { el().pl(ml).pr(mr).child(inner) } else { inner };
        let align = match frame.vertical {
            None => InlineAlign::TextCenter,
            Some(VerticalAlign::Top) => InlineAlign::TextTop,
            Some(VerticalAlign::Middle) => InlineAlign::Middle,
            Some(VerticalAlign::Bottom) => InlineAlign::TextBottom,
        };
        Some((InlineBox::new(total_w, total_h).align(align), child))
    }

    /// `block`, or, where a picture or inline box among its words is too wide to stand in their
    /// line, the words before it, that wide item in a row of its own, and the words after it: as a
    /// browser sets an inline item wider than its line on a line of its own, never wider than its
    /// room.
    pub(super) fn apart<'b>(&self, block: &'b Block, setting: Setting) -> Vec<Cow<'b, Block>> {
        let text = match block {
            Block::Paragraph(text) | Block::Heading(Heading { text, .. }) => text,
            _ => return vec![Cow::Borrowed(block)],
        };
        let room = setting.room.unwrap_or(NARROWEST_LINE);
        let (wide_pics, standing_pics): (Vec<&TextPicture>, Vec<&TextPicture>) =
            text.pictures().iter().partition(|picture| self.standing(&picture.image, setting) == Standing::Apart);
        let (wide_boxes, standing_boxes): (Vec<&TextBox>, Vec<&TextBox>) = text
            .boxes()
            .iter()
            .partition(|boxed| self.inline_box_size(&boxed.frame, setting).is_some_and(|[w, _]| w > room));
        if wide_pics.is_empty() && wide_boxes.is_empty() {
            return vec![Cow::Borrowed(block)];
        }
        let mut wide: Vec<(usize, Atom)> = Vec::with_capacity(wide_pics.len() + wide_boxes.len());
        for pic in wide_pics {
            wide.push((pic.at, Atom::Image(pic.image.clone())));
        }
        for boxed in wide_boxes {
            wide.push((boxed.at, Atom::Frame(boxed.frame.clone())));
        }
        wide.sort_by_key(|(at, _)| *at);

        let text = text
            .clone()
            .with_pictures(standing_pics.into_iter().cloned().collect())
            .with_boxes(standing_boxes.into_iter().cloned().collect());
        let words = |range: Range<usize>| {
            let words = text.slice(range);
            let shows = !words.content().trim().is_empty() || !words.pictures().is_empty() || !words.boxes().is_empty();
            let block = match block {
                Block::Heading(heading) => Block::Heading(Heading { level: heading.level, text: words }),
                _ => Block::Paragraph(words),
            };
            shows.then_some(Cow::Owned(block))
        };
        let mut blocks = Vec::with_capacity(2 * wide.len() + 1);
        let mut from = 0;
        for (at, atom) in wide {
            blocks.extend(words(from..at));
            blocks.push(Cow::Owned(Block::Inline(vec![atom])));
            from = at;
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
