//! Lines of text as they were laid out: each run in its own typeface, size, colour and emphasis, and
//! what it leaves unset in its block's; links; and the room kept for what stands among the words.
//!
//! A block's lines are one element, so that it reads, selects and copies as one text: a line that
//! ends because it is full ends in a line break that isn't copied. A box of no width holds each line
//! as tall as it was laid out, whatever is in it, with its letters on its baseline.

use std::ops::Range;

use ore_core::document::{Case, Href, Style, Text};
use ore_layout::{Line, Lines, Marked};
use ore_ui::{space, widgets};
use rune::{
    Align, Color, Direction, El, InlineBox, LineLayout, Link, LinkPaint, Span, SpanStyle, TextCase, TextStyle, Tx, el,
    rich,
};

use crate::Source;
use crate::fragments::{Painter, paint};

/// How tall Rune is told a block's lines are: less than any text, so that the box holding each says.
const FLAT: f32 = 1.0;

/// Lines of text as drawn: with a line break where a full line ends.
struct Broken {
    text: String,
    /// Where in the text as its page has it they start.
    from: usize,
    /// Where each break added stands in that.
    breaks: Vec<usize>,
}

impl Broken {
    fn of(lines: &Lines<'_>) -> Self {
        let content = lines.text.content();
        let from = lines.lines.first().map_or(0, |line| line.range.start);
        let mut broken = Self { text: String::new(), from, breaks: Vec::new() };
        let mut from = from;
        for line in &lines.lines {
            // From the end of the line before, so that the break its page has there comes along.
            broken.text.push_str(&content[from..line.range.end]);
            from = line.range.end;
            if line.wraps {
                broken.text.push('\n');
                broken.breaks.push(from);
            }
        }
        broken
    }

    /// Where the letter at `at` of the page's text is in it: past a break added there.
    fn start(&self, at: usize) -> usize {
        at.saturating_sub(self.from) + self.breaks.partition_point(|added| *added <= at)
    }

    /// Where the letters before `at` end in it: before a break added there.
    fn end(&self, at: usize) -> usize {
        at.saturating_sub(self.from) + self.breaks.partition_point(|added| *added < at)
    }

    /// What it has of `range` of the page's text.
    fn range(&self, range: &Range<usize>) -> Range<usize> {
        let start = self.start(range.start).min(self.text.len());
        start..self.end(range.end).clamp(start, self.text.len())
    }
}

/// How the runs of a block's text differ from the block's own type, as Rune takes that.
#[derive(Default)]
struct Runs {
    spans: Vec<Span>,
    styles: Vec<SpanStyle>,
    strikes: Vec<(usize, usize, Option<Color>)>,
    overlines: Vec<(usize, usize, Option<Color>)>,
    cases: Vec<(Range<usize>, TextCase)>,
}

/// A stretch of text set alike throughout, in a link or in none.
struct Stretch {
    bytes: Range<usize>,
    style: Style,
    is_link: bool,
}

/// `text` in stretches set alike, but for those that are set as its block is.
fn stretches(text: &Text) -> Vec<Stretch> {
    let mut cuts: Vec<usize> = text.styles().iter().flat_map(|run| [run.range.start, run.range.end]).collect();
    cuts.extend(text.links().iter().flat_map(|link| [link.range.start, link.range.end]));
    cuts.sort_unstable();
    cuts.dedup();
    let (mut styles, mut links) = (text.styles().iter().peekable(), text.links().iter().peekable());
    let mut stretches = Vec::with_capacity(cuts.len());
    for bytes in cuts.windows(2).map(|cut| cut[0]..cut[1]) {
        while styles.next_if(|run| run.range.end <= bytes.start).is_some() {}
        while links.next_if(|link| link.range.end <= bytes.start).is_some() {}
        let style = styles.peek().filter(|run| run.range.start <= bytes.start).map(|run| run.style);
        let is_link = links.peek().is_some_and(|link| link.range.start <= bytes.start);
        if style.is_some() || is_link {
            stretches.push(Stretch { bytes, style: style.unwrap_or_default(), is_link });
        }
    }
    stretches
}

impl<H: 'static, S: Source<H>> Painter<'_, '_, H, S> {
    /// `lines` in a box `size` large: what the page gives no colour in `ink`. A link reads as the text
    /// around it, underlined unless the page took the line away; pressing it goes through
    /// [`Source::follow`] where the page [follows links](Source::follows_links).
    pub fn lines(&self, lines: &Lines<'_>, size: [f32; 2], ink: Color) -> El {
        let broken = Broken::of(lines);
        let base = self.page.typefaces.style(&lines.font(&Style::PLAIN), self.times);
        let runs = self.runs(lines, &broken, base, ink);
        let direction = if lines.right_to_left { Direction::Rtl } else { Direction::Ltr };
        let places = lines.lines.iter().map(|line| {
            let from = if lines.right_to_left { size[0] - line.left - line.width } else { line.left };
            LineLayout { first_line_x: from * self.times, wrap_x: 0.0, nowrap: true }
        });
        let places = places.collect();
        let text = rich(broken.text.clone(), runs.spans);
        let mut element = widgets::selectable(self.page.k, text)
            .font(TextStyle { line_height: FLAT, ..base })
            .color(ink)
            .align(Align::Start)
            .dir(direction)
            .nowrap()
            .line_layouts(places)
            // A text apart from the one before it copies as a paragraph does, a blank line between.
            .copy_breaks(if lines.apart { 2 } else { 1 }, 1)
            .span_styles(runs.styles)
            .strikes(runs.strikes)
            .overlines(runs.overlines)
            .text_case_ranges(runs.cases);
        let mut bottom = 0.0;
        for line in &lines.lines {
            // From the line before to its own bottom, its letters on its baseline.
            let above = line.top - bottom;
            element = element.inline(
                broken.start(line.range.start),
                self.held(above + line.height, above + line.baseline),
                el(),
            );
            bottom = line.top + line.height;
            for slot in &line.slots {
                let is_last = line.wraps && slot.at >= line.range.end;
                let at = if is_last { broken.end(slot.at) } else { broken.start(slot.at) };
                element = element.inline(at, InlineBox::new(slot.width * self.times, 0.0), el());
            }
        }
        for (n, at) in broken.breaks.iter().enumerate() {
            let added = at - broken.from + n..at - broken.from + n + 1;
            element = element.uncopied(added.clone()).a11y_replace(added, " ");
        }
        if let Some(marker) = self.marker.take() {
            element = element.copy_prefix(marker);
        }
        self.linking(element, lines, &broken, ink)
    }

    /// `marked` alone on its line.
    pub fn word(&self, marked: &Marked, ink: Color) -> El {
        let style = TextStyle { line_height: FLAT, ..self.page.typefaces.style(&marked.font, self.times) };
        let line = self.held(marked.baseline, marked.baseline);
        rich(marked.text.clone(), Vec::new()).font(style).color(ink).nowrap().inline(0, line, el())
    }

    /// Room of no width that makes its line `height` tall, its letters `baseline` below its top.
    fn held(&self, height: f32, baseline: f32) -> InlineBox {
        InlineBox::new(0.0, height * self.times).baseline(baseline * self.times)
    }

    /// How each run of `lines` differs from their `base`.
    fn runs(&self, lines: &Lines<'_>, broken: &Broken, base: TextStyle, ink: Color) -> Runs {
        let c = &self.page.k.c;
        let base_is_code = lines.font(&Style::PLAIN).code;
        let mut runs = Runs::default();
        for Stretch { bytes, style, is_link } in stretches(lines.text) {
            let set = self.page.typefaces.style(&lines.font(&style), self.times);
            let over = broken.range(&bytes);
            let (start, end) = (over.start, over.end);
            if start == end {
                continue;
            }
            let color = style.color.map(paint);
            let rule = style.rule.map(paint).or(color);
            let mut span = Span::new(start, end);
            if set.size != base.size {
                span = span.size(set.size);
            }
            if set.weight != base.weight {
                span = span.weight(set.weight);
            }
            if set.italic {
                span = span.italic();
            }
            if let Some(color) = color {
                span = span.color(color);
            }
            if let Some(background) = style.background {
                span = span.bg(paint(background), 0.0);
            } else if style.code && !base_is_code && !self.page.is_designed() {
                span = span.bg(c.surface_weak, space::XS / 2.0);
            }
            if style.underline {
                span = span.underline(rule.unwrap_or(ink));
            } else if is_link && !style.unlined {
                span = span.underline(rule.unwrap_or(c.border_strong));
            }
            runs.spans.push(span);
            let mut other = SpanStyle::new(start, end);
            if set.family != base.family {
                other = other.family(set.family);
            }
            if set.tracking != base.tracking {
                other = other.letter_spacing(set.tracking);
            }
            if !style.raised.is_zero() {
                other = other.baseline_offset(style.raised.get() * self.times);
            }
            if other.has_effect() {
                runs.styles.push(other);
            }
            if style.strike {
                runs.strikes.push((start, end, rule));
            }
            if style.overline {
                runs.overlines.push((start, end, rule));
            }
            match style.case {
                Some(Case::Upper) => runs.cases.push((over, TextCase::Uppercase)),
                Some(Case::Lower) => runs.cases.push((over, TextCase::Lowercase)),
                Some(Case::Words) => {
                    runs.cases.extend(word_starts(&broken.text, over).map(|letter| (letter, TextCase::Uppercase)))
                }
                None => {}
            }
        }
        for line in &lines.lines {
            self.spread(line, lines, broken, &mut runs.styles);
        }
        runs
    }

    /// Adds the room `line` has between its words besides their spaces' own.
    fn spread(&self, line: &Line, lines: &Lines<'_>, broken: &Broken, styles: &mut Vec<SpanStyle>) {
        let has_spacing = lines.text.styles().iter().any(|run| !run.style.spacing.is_zero());
        if line.spread == 0.0 && !has_spacing {
            return;
        }
        let words = lines.text.content()[line.range.clone()].trim_end_matches(' ');
        for (at, space) in words.match_indices([' ', '\u{a0}']) {
            let at = line.range.start + at;
            let run = lines.text.styles().iter().find(|run| run.range.contains(&at)).map(|run| run.style);
            let run = run.unwrap_or_default();
            let tracking = self.page.typefaces.style(&lines.font(&run), self.times).tracking;
            let room = tracking + (run.spacing.get() + line.spread) * self.times;
            let start = broken.start(at);
            styles.push(SpanStyle::new(start, start + space.len()).letter_spacing(room));
        }
    }

    /// `element`, showing `lines`, with its links pressed through [`Source::follow`].
    fn linking(&self, element: El, lines: &Lines<'_>, broken: &Broken, ink: Color) -> El {
        let source = self.page.source;
        let links = lines.text.links().iter().map(|link| (broken.range(&link.range), link.href.as_str()));
        let mut links = links.filter(|(over, _)| !over.is_empty()).peekable();
        if links.peek().is_none() || !source.follows_links() {
            return element;
        }
        let element = links.fold(element, |element, (over, href)| {
            element.link(Link::new(over, href).href(href).help(href).hover(LinkPaint::new().underline(ink)))
        });
        // Each link's id is its address, which reads back as the same link.
        element.on_link(move |host: &mut H, id: &str, tx: &mut Tx| {
            if let Some(href) = Href::parse(id) {
                source.follow(host, &href, tx);
            }
        })
    }
}

/// The first letter of each word of `text` that starts in `range`.
fn word_starts(text: &str, range: Range<usize>) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut inside = text[..range.start].chars().next_back().is_some_and(char::is_alphanumeric);
    text[range.clone()].char_indices().filter_map(move |(at, letter)| {
        let is_first = !inside && letter.is_alphanumeric();
        inside = letter.is_alphanumeric() || inside && letter == '\'';
        let at = range.start + at;
        is_first.then(|| at..at + letter.len_utf8())
    })
}

#[cfg(test)]
mod tests;
