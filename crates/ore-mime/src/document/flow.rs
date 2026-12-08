//! The paragraph being written: text appended a piece at a time as a page lays it out, with the
//! style each piece is set in and the link it is part of.

use ore_core::document::{Href, LineHeight, LinkSpan, Style, Styled, Text, TextSize, web_addresses};

/// What sets how tall a line of text is: its size and line height.
type Metrics = (Option<TextSize>, Option<LineHeight>);

fn metrics(style: Style) -> Metrics {
    (style.size, style.line)
}

/// A paragraph in progress.
#[derive(Debug, Default)]
pub(crate) struct Flow {
    content: String,
    styles: Vec<Styled>,
    links: Vec<LinkSpan>,
    /// Where the run in `style` started.
    run_start: usize,
    style: Style,
    /// The link open now, and where in this paragraph it started.
    link: Option<(usize, Href)>,
    /// Whitespace met since the last text: one space before the next text on the line.
    space_before: bool,
    /// Whether anything written shows: see [`Flow::has_text`].
    shows: bool,
    /// Whether anything written holds a line open, showing or not: a no-break space or padding
    /// that takes no room does, as collapsed whitespace doesn't.
    holds_line: bool,
    /// The metrics of the text that starts the last line that shows anything.
    line_metrics: Option<Metrics>,
}

impl Flow {
    /// Appends `text` in `style`. Whitespace shows as one space between words and none at the start
    /// of a line, unless `keeps_whitespace`; a line break written as CR LF or CR is one `\n` either
    /// way.
    pub fn push(&mut self, text: &str, style: Style, keeps_whitespace: bool) {
        self.restyle(style);
        let visible = text.chars().any(shows);
        if visible && (self.at_line_start() || self.line_metrics.is_none()) {
            self.line_metrics = Some(metrics(style));
        }
        self.shows |= visible;
        self.holds_line |= text.chars().any(|c| !is_collapsible(c) || keeps_whitespace && matches!(c, ' ' | '\t'));
        if keeps_whitespace {
            let mut chars = text.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '\r' if chars.peek() == Some(&'\n') => {}
                    '\r' => self.content.push('\n'),
                    c => self.content.push(c),
                }
            }
            self.space_before = false;
            return;
        }
        for (index, word) in text.split(is_collapsible).enumerate() {
            // Whitespace before every word but the first.
            self.space_before |= index > 0;
            if word.is_empty() {
                continue;
            }
            if self.space_before && !self.at_line_start() {
                self.push_space();
            }
            self.content.push_str(word);
            self.space_before = false;
        }
    }

    /// The space between two words. It belongs to neither a run nor a link that starts at it: a
    /// space before a link is not underlined with it.
    fn push_space(&mut self) {
        let at = self.content.len();
        self.content.push(' ');
        if self.run_start == at {
            self.run_start += 1;
        }
        if let Some((start, _)) = &mut self.link
            && *start == at
        {
            *start += 1;
        }
    }

    /// `<br>`: every one starts a new line.
    pub fn line_break(&mut self) {
        self.content.push('\n');
        self.space_before = false;
    }

    /// The edge of a block that sits on lines of its own (`div`): the text before it ends its line,
    /// once.
    pub fn end_line(&mut self) {
        if !self.at_line_start() {
            self.content.push('\n');
        }
        self.space_before = false;
    }

    /// Starts a link to `href` here, ending any link open now.
    pub fn open_link(&mut self, href: Href) {
        self.close_link();
        self.link = Some((self.content.len(), href));
    }

    pub fn close_link(&mut self) {
        if let Some((start, href)) = self.link.take() {
            self.links.push(LinkSpan { range: start..self.content.len(), href });
        }
    }

    /// The link open now: where a picture inside it goes.
    pub fn link(&self) -> Option<&Href> {
        self.link.as_ref().map(|(_, href)| href)
    }

    /// Whether anything shows yet: text other than whitespace and characters that take no room.
    pub fn has_text(&self) -> bool {
        self.shows
    }

    /// Whether `text` in `style` would start the line now in other metrics than the line before
    /// it. Each line of a page is as tall as its own text, which the lines of one paragraph can't
    /// be, so such a line starts a paragraph of its own: see [`Flow::take_before_line`].
    pub fn changes_metrics(&self, text: &str, style: Style) -> bool {
        self.shows
            && self.at_line_start()
            && text.chars().any(shows)
            && self.line_metrics.is_some_and(|line| line != metrics(style))
    }

    /// The paragraph before a line in other metrics, as [`Flow::take`] gives it, but with the
    /// blank lines that end it kept, as lines of a no-break space in the style before them.
    pub fn take_before_line(&mut self) -> Option<Text> {
        let breaks = self.content.len() - self.content.trim_end_matches('\n').len();
        if breaks > 1 {
            self.content.truncate(self.content.len() - breaks);
            (1..breaks).for_each(|_| self.content.push_str("\n\u{a0}"));
        }
        self.take()
    }

    /// The paragraph written so far, without blank lines at either end or whitespace after it, its
    /// web addresses made links. When nothing in it shows but something holds a line open, as a
    /// paragraph of a no-break space does, it is that blank line, as tall as its text; `None` when
    /// it holds nothing. A link or style open now carries on into the next paragraph.
    pub fn take(&mut self) -> Option<Text> {
        let style = self.style;
        self.restyle(Style::default());
        let link = self.link.as_ref().map(|(_, href)| href.clone());
        self.close_link();
        let content = std::mem::take(&mut self.content);
        let styles = std::mem::take(&mut self.styles);
        let links = std::mem::take(&mut self.links);
        self.run_start = 0;
        self.space_before = false;
        self.style = style;
        self.link = link.map(|href| (0, href));
        let holds_line = std::mem::take(&mut self.holds_line);
        self.line_metrics = None;
        if !std::mem::take(&mut self.shows) {
            return holds_line.then(|| blank_line(&content, &styles));
        }

        // Blank lines go from the start, the first line's indent stays; whitespace that shows as
        // nothing goes from the end, as a line of a no-break space stays.
        let leading = content.len() - content.trim_start().len();
        let start = content[..leading].rfind('\n').map_or(0, |line_break| line_break + 1);
        let end = content.trim_end_matches(is_collapsible).len();
        let shift =
            |range: std::ops::Range<usize>| range.start.clamp(start, end) - start..range.end.clamp(start, end) - start;
        let trimmed = content[start..end].to_owned();
        let styles = styles.into_iter().map(|styled| Styled { range: shift(styled.range), ..styled }).collect();
        let mut links: Vec<LinkSpan> = links
            .into_iter()
            .map(|link| LinkSpan { range: shift(link.range), ..link })
            .filter(|l| !l.range.is_empty())
            .collect();
        links.extend(text_links(&trimmed, &links));
        Some(Text::new(trimmed, styles, links))
    }

    fn at_line_start(&self) -> bool {
        self.content.is_empty() || self.content.ends_with('\n')
    }

    /// Ends the run in the current style when `style` differs from it.
    fn restyle(&mut self, style: Style) {
        if style == self.style {
            return;
        }
        if self.content.len() > self.run_start {
            self.styles.push(Styled { range: self.run_start..self.content.len(), style: self.style });
        }
        self.run_start = self.content.len();
        self.style = style;
    }
}

/// A line that shows nothing, as tall as the text of `styles` that holds it open in `content`.
fn blank_line(content: &str, styles: &[Styled]) -> Text {
    let holder = content.find(|c| !is_collapsible(c)).unwrap_or(0);
    let held =
        styles.iter().find(|styled| styled.range.contains(&holder)).map_or_else(Style::default, |styled| styled.style);
    let style = Style { size: held.size, line: held.line, ..Style::default() };
    let line = "\u{a0}";
    Text::new(line.to_owned(), vec![Styled { range: 0..line.len(), style }], Vec::new())
}

/// The web addresses written as text in `content`, outside its `links`, as links to themselves.
fn text_links(content: &str, links: &[LinkSpan]) -> Vec<LinkSpan> {
    let mut existing = links.iter().map(|link| link.range.clone()).collect::<Vec<_>>();
    existing.sort_by_key(|range| range.start);
    let mut next = existing.iter().peekable();
    web_addresses(content)
        .filter(|range| {
            while next.peek().is_some_and(|link| link.end <= range.start) {
                next.next();
            }
            next.peek().is_none_or(|link| link.start >= range.end)
        })
        .filter_map(|range| Some(LinkSpan { href: Href::parse(&content[range.clone()])?, range }))
        .collect()
}

/// Whether `c` shows: neither whitespace nor a character that takes no room.
fn shows(c: char) -> bool {
    !c.is_whitespace() && !is_invisible(c)
}

/// Whitespace a page shows as one space: HTML's ASCII whitespace. A no-break space is not.
fn is_collapsible(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{C}')
}

/// Characters that take no room, which newsletters repeat to pad a preview line: zero-width
/// spaces and joiners, the combining grapheme joiner, the soft hyphen, the word joiner and the
/// byte order mark.
pub(crate) fn is_invisible(c: char) -> bool {
    matches!(c, '\u{AD}' | '\u{34F}' | '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}')
}

#[cfg(test)]
mod tests;
