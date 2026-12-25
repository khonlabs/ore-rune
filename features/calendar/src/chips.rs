//! Events as the views draw them: a block in the day and week grids, as tall as the event is long,
//! a bar across the days of an all-day event, and a line in a month's day for the rest. Each is a
//! bare shape: the pen puts it in the person's hands ([`Pen::drawn`]), or it is [`lifted`] where a
//! drag would land its event.

use jiff::tz::TimeZone;
use ore_calendar::layout::{Continues, takes_whole_days};
use ore_calendar::occurrence::Occurrence;
use ore_ui::{icons, space};
use rune::{Color, El, TextStyle, col, el, icon, row, text};
use rune_kit::Kit;

use crate::look::{Answer, FILL, Look};
use crate::pen::Pen;
use crate::when;

/// One lane of bars across days, and one line in a month's day.
pub(crate) const LANE: f32 = 24.0;
/// A bar or a line inside its lane.
pub(crate) const BAR: f32 = 20.0;
/// Between events side by side, and around a bar.
pub(crate) const GAP: f32 = 2.0;
/// The solid edge of an event on the person's calendar.
const EDGE: f32 = 3.0;
/// How tall a line of an event's words is.
const LINE: f32 = 14.0;
/// How tall a block is that has room for its title alone.
pub(crate) const ONE_LINE: f32 = LINE + 2.0 * GAP;
/// The rounding of an event's corners: small, as events are small shapes.
const RADIUS: f32 = 4.0;
/// How thick the ring of an invitation's dot is.
const DOT_RING: f32 = 1.5;
/// A block narrower than this cuts its title rather than break it between letters.
pub(crate) const NARROW: f32 = 64.0;
/// A block this wide has room for a short title and its time on one line.
const TIME_BESIDE_TITLE: f32 = 176.0;
/// A block this wide has room for when its event starts and ends, "09:00 – 10:30"; a narrower one
/// for when it starts, down to the width of that.
const START_AND_END: f32 = 72.0;
const START: f32 = 32.0;
/// A day of the month this wide has room for a few letters of a title after its start: a narrower
/// one keeps to the title, which tells one event from another.
const TIME_BEFORE_TITLE: f32 = 12.0 * space::GRID;
/// The mark of an event's kind before its title.
const SYMBOL: f32 = 10.0;

/// An event's title: small and strong.
fn title_style(kit: &Kit) -> TextStyle {
    TextStyle { weight: ore_ui::display::MEDIUM, ..kit.ty.small }.lh(LINE)
}

/// An event's time or place, under or beside its title: small and quiet, its figures lined up.
fn detail_style(kit: &Kit) -> TextStyle {
    kit.ty.small.lh(LINE)
}

impl<H> Pen<'_, H> {
    /// An event in the day and week grids, `width` by `height` points, keyed `key`: its title, its
    /// time and its place, as far as the block has room for them. Its first line is keyed
    /// [`title_key`].
    pub(crate) fn block(&self, occurrence: &Occurrence, look: &Look, [width, height]: [f32; 2], key: &str) -> El {
        let kit = &self.scheme.kit;
        let edge = if look.has_edge() { EDGE } else { 0.0 };
        let room = [width - edge - 2.0 * space::XS, height - 2.0 * GAP];
        let mut shape = col()
            .h_full()
            .pl(edge + space::XS)
            .pr(space::XS)
            .py(GAP)
            .radius(RADIUS)
            .clip_rounded(RADIUS)
            .label(label(occurrence, look, self.zone))
            .role("button")
            .children(block_words(occurrence, look, room, self.zone, kit, title_key(key)));
        if edge > 0.0 {
            shape = shape.child(el().pin(Some(0.0), Some(0.0), None, Some(0.0)).w(edge).fill(look.mark()));
        }
        look.paint(shape, kit.c.bg_base)
    }

    /// An event drawn across days, as tall as a bar: its title and, for one at a time of day, its
    /// start. Where it carries on beyond what shows of it, its end is square, with a chevron.
    pub(crate) fn bar(&self, occurrence: &Occurrence, look: &Look, continues: Continues) -> El {
        let kit = &self.scheme.kit;
        let muted = look.quiet_ink(kit);
        let (start, end) = (if continues.before { 0.0 } else { RADIUS }, if continues.after { 0.0 } else { RADIUS });
        let mut shape = row()
            .h(BAR)
            .px(space::XS + GAP)
            .gap(space::XS)
            .center_y()
            .corners([start, end, end, start])
            .clip_rounded(RADIUS)
            .label(label(occurrence, look, self.zone))
            .role("button");
        if continues.before {
            shape = shape.child(icon(&icons::PREVIOUS, 10.0).color(muted));
        }
        shape = shape.child(title_text(look, title_style(kit), look.ink(kit), 1).shrink());
        if !takes_whole_days(&occurrence.time, self.zone) {
            let start = when::start(&occurrence.time, self.zone);
            shape = shape.child(text(start).font(detail_style(kit)).color(muted).truncate());
        }
        shape = shape.child(el().grow(1.0));
        if continues.after {
            shape = shape.child(icon(&icons::NEXT, 10.0).color(muted));
        }
        look.paint(shape, kit.c.bg_base)
    }

    /// An event of a single day in the month, `width` points wide and as tall as a bar: a dot of its
    /// colour, its start where there is room beside its title, and its title. Only a picked one is
    /// filled, so a crowded month stays calm.
    pub(crate) fn line(&self, occurrence: &Occurrence, look: &Look, width: f32) -> El {
        let kit = &self.scheme.kit;
        let mut shape = row()
            .h(BAR)
            .px(space::XS)
            .gap(space::XS)
            .center_y()
            .radius(RADIUS)
            .label(label(occurrence, look, self.zone))
            .role("button")
            .child(dot(look));
        if width >= TIME_BEFORE_TITLE {
            let start = when::start(&occurrence.time, self.zone);
            shape = shape.child(text(start).font(detail_style(kit)).color(look.quiet_ink(kit)));
        }
        shape = shape.child(title_text(look, kit.ty.small, look.ink(kit), 1).shrink());
        if look.picked {
            shape = shape.fill(look.tint.alpha(FILL));
        }
        shape
    }
}

/// The key of the first line of the block keyed `key`: its title, or its title and start.
pub(crate) fn title_key(key: &str) -> String {
    format!("{key}-title")
}

/// The most of an event's words that fit `[width, height]`, line under line: the whole title, its time and its
/// place; a shorter title with them; title and time; or one line. A narrow block says when its
/// event starts alone, or leaves the time out, rather than cut it short. The first line is keyed
/// `first_key`.
fn block_words(
    occurrence: &Occurrence,
    look: &Look,
    [width, height]: [f32; 2],
    zone: &TimeZone,
    kit: &Kit,
    first_key: String,
) -> Vec<El> {
    let (title, detail) = (title_style(kit), detail_style(kit));
    let narrow = width < NARROW;
    let ink = look.ink(kit);
    let muted = look.quiet_ink(kit);
    let start = || when::start(&occurrence.time, zone);
    if height < 2.0 * LINE {
        // One line: the title, and its start beside it where there's room for both.
        let mut line = row().key(first_key).w_full().gap(space::XS).child(title_text(look, title, ink, 1).shrink());
        if width >= TIME_BESIDE_TITLE {
            line = line.child(text(start()).font(detail).color(muted).truncate());
        }
        return vec![line];
    }
    // Whole lines only: the title and the time first, then the place, then more of the title.
    let room = (height / LINE).floor() as usize;
    let time = if width >= START_AND_END {
        Some(when::start_and_end(&occurrence.time, zone))
    } else {
        (width >= START).then(start)
    };
    let location = if look.readable && room > 2 && time.is_some() { occurrence.event.location.trim() } else { "" };
    let details = if location.is_empty() { 1 } else { 2 };
    let title_lines = if narrow { 1 } else { room.saturating_sub(details).clamp(1, 3) };
    let place_lines = if narrow { 1 } else { room.saturating_sub(title_lines + 1).clamp(1, 2) };
    let mut lines = vec![title_text(look, title, ink, title_lines).key(first_key)];
    lines.extend(time.map(|time| text(time).font(detail).color(muted).truncate()));
    if !location.is_empty() {
        lines.push(text(location.to_owned()).font(detail).color(muted).wrap_anywhere().max_lines(place_lines));
    }
    lines
}

/// An event's title on at most `lines` lines, cut short where one runs out of room, its kind's
/// mark before it, struck through when declined.
pub(crate) fn title_text(look: &Look, style: TextStyle, ink: Color, lines: usize) -> El {
    let mut words = text(look.title.clone()).font(style).color(ink);
    words = if lines > 1 { words.wrap_anywhere().max_lines(lines) } else { words.truncate() };
    if look.answer == Answer::Declined {
        words = words.strike(0, look.title.len(), None);
    }
    match look.symbol {
        Some(symbol) => row()
            .gap(space::XS)
            .min_w(0.0)
            // In the middle of the title's first line.
            .child(icon(symbol, SYMBOL).color(ink).mt((style.line_height - SYMBOL) / 2.0))
            .child(words.grow(1.0).min_w(0.0)),
        None => words,
    }
}

/// `shape`, a bare event where a drag would land it: lifted off the page on its own ground and a
/// shadow, over whatever is there. A screen reader hears of the change once it is made.
pub(crate) fn lifted(shape: El, kit: &Kit) -> El {
    let ground = col().radius(RADIUS).fill(kit.c.bg_base).a11y_hidden().child(shape);
    kit.elevate(ground, &kit.elevation.raised)
}

/// A dot of an event's colour: filled, or a ring while the invitation waits for an answer.
pub(crate) fn dot(look: &Look) -> El {
    let dot = el().size(space::SM, space::SM).radius(space::XS);
    match look.answer {
        Answer::Awaiting => dot.border(DOT_RING, look.mark()),
        Answer::Confirmed | Answer::Maybe | Answer::Declined => dot.fill(look.mark()),
    }
}

/// `chip` over `span` of `columns` equal ones from `first`, `top` points down, with `gap` on either
/// side of it: by fractions of the width it is laid in, whatever that is.
pub(crate) fn across(chip: El, [first, span, columns]: [usize; 3], top: f32, gap: f32) -> El {
    let fraction = |count: usize| count as f32 / columns.max(1) as f32;
    let after = columns.saturating_sub(first + span);
    chip.pin(None, Some(top), None, None).left_frac(fraction(first)).right_frac(fraction(after)).mx(gap)
}

/// What a screen reader says of an event: its title, its day and time, the person's answer and its
/// calendar, which its colour says on the page.
pub(crate) fn label(occurrence: &Occurrence, look: &Look, zone: &TimeZone) -> String {
    let answer = match look.answer {
        Answer::Awaiting => "awaiting your answer",
        Answer::Maybe => "maybe",
        Answer::Declined => "declined",
        Answer::Confirmed => "",
    };
    let when = when::spoken(&occurrence.time, zone);
    let parts = [look.title.as_str(), when.as_str(), answer, look.calendar.as_str()];
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")
}
