//! Events as the views draw them: a block in the day and week grids, as tall as the event is long,
//! and a bar across the days of an all-day event. A press picks the event.

use jiff::tz::TimeZone;
use ore_calendar::occurrence::Occurrence;
use ore_ui::{Scheme, icons, space};
use rune::{Color, El, TextStyle, col, el, icon, row, text};
use rune_kit::Kit;

use crate::look::{Answer, Look};
use crate::{CalendarHost, when};

/// One lane of bars across days, and one line in a month's day.
pub(crate) const LANE: f32 = 24.0;
/// A bar or a line inside its lane.
pub(crate) const BAR: f32 = 20.0;
/// Between events side by side, and around a bar.
pub(crate) const GAP: f32 = 2.0;
/// The solid edge of an event on the person's calendar.
const EDGE: f32 = 3.0;
/// The rounding of an event's corners: small, as events are small shapes.
const RADIUS: f32 = 4.0;
/// A block narrower than this cuts its title rather than break it between letters.
const NARROW: f32 = 64.0;
/// A block this wide has room for a short title and its time on one line.
const TIME_BESIDE_TITLE: f32 = 176.0;

/// An event's title: small and strong.
pub(crate) fn title_style(kit: &Kit) -> TextStyle {
    TextStyle { weight: 600.0, ..kit.ty.small }.lh(14.0)
}

/// An event's time or place, under or beside its title: small and quiet, its figures lined up.
pub(crate) fn detail_style(kit: &Kit) -> TextStyle {
    kit.ty.small.lh(14.0)
}

/// An event in the day and week grids, `width` by `height` points: its title, its time and its
/// place, as far as the block has room for them.
pub(crate) fn block<H: CalendarHost>(
    occurrence: &Occurrence,
    look: &Look,
    [width, height]: [f32; 2],
    zone: &TimeZone,
    scheme: &Scheme,
) -> El {
    let kit = &scheme.kit;
    let edge = if look.has_edge() { EDGE } else { 0.0 };
    let room = [width - edge - 2.0 * space::XS, height - 2.0 * GAP];
    let content = block_text(occurrence, look, room, zone, kit);
    let mut shape =
        row().w_full().h_full().radius(RADIUS).clip_rounded(RADIUS).label(label(occurrence, look, zone)).role("button");
    if edge > 0.0 {
        shape = shape.child(el().w(edge).h_full().fill(look.tint));
    }
    let shape = shape.child(col().grow(1.0).min_w(0.0).h_full().px(space::XS).py(GAP).child(content));
    picks::<H>(look.paint(shape, kit.c.bg_base), occurrence, look)
}

/// The most of an event's words that fit `[width, height]`: the whole title, its time and its
/// place; a shorter title with them; title and time; or one line.
fn block_text(occurrence: &Occurrence, look: &Look, [width, height]: [f32; 2], zone: &TimeZone, kit: &Kit) -> El {
    let (title, detail) = (title_style(kit), detail_style(kit));
    let narrow = width < NARROW;
    let ink = look.ink(kit);
    let muted = kit.c.text_muted;
    if height < title.line_height + detail.line_height {
        // One line: the title, and its start beside it where there's room for both.
        let mut line = row().w_full().gap(space::XS).child(title_text(look, title, ink).truncate().shrink());
        if width >= TIME_BESIDE_TITLE {
            let start = occurrence.time.window(zone).start;
            line = line.child(text(when::time(start, zone)).font(detail).color(muted).truncate());
        }
        return line;
    }
    let location = occurrence.event.location.trim();
    let details = if location.is_empty() { 1.0 } else { 2.0 };
    let title_lines = ((height - details * detail.line_height) / title.line_height).floor().clamp(1.0, 3.0);
    let title_lines = if narrow { 1 } else { title_lines as usize };
    let mut lines = col()
        .w_full()
        .child(title_text(look, title, ink).wrap().max_lines(title_lines))
        .child(text(when::range(&occurrence.time, zone)).font(detail).color(muted).truncate());
    if !location.is_empty() {
        lines = lines.child(text(location.to_owned()).font(detail).color(muted).wrap().max_lines(2));
    }
    lines
}

/// An event's title, its kind's mark before it, struck through when declined.
fn title_text(look: &Look, style: TextStyle, ink: Color) -> El {
    let mut words = text(look.title.clone()).font(style).color(ink);
    if look.answer == Answer::Declined {
        words = words.strike(0, look.title.len(), None);
    }
    match look.symbol {
        Some(symbol) => row()
            .gap(space::XS)
            .min_w(0.0)
            .child(icon(symbol, 10.0).color(ink).mt(2.0))
            .child(words.grow(1.0).min_w(0.0)),
        None => words,
    }
}

/// Where an event drawn across days carries on beyond what the page shows: its ends there are
/// square, with a chevron.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Continues {
    pub before: bool,
    pub after: bool,
}

/// An event drawn across days, as tall as a bar: its title and, for one at a time of day, its
/// start.
pub(crate) fn bar<H: CalendarHost>(
    occurrence: &Occurrence,
    look: &Look,
    continues: Continues,
    zone: &TimeZone,
    scheme: &Scheme,
) -> El {
    let kit = &scheme.kit;
    let ink = look.ink(kit);
    let muted = kit.c.text_muted;
    let (start, end) = (if continues.before { 0.0 } else { RADIUS }, if continues.after { 0.0 } else { RADIUS });
    let mut shape = row()
        .w_full()
        .h(BAR)
        .px(space::XS + GAP)
        .gap(space::XS)
        .center_y()
        .corners([start, end, end, start])
        .clip_rounded(RADIUS)
        .label(label(occurrence, look, zone))
        .role("button");
    if continues.before {
        shape = shape.child(icon(&icons::PREVIOUS, 10.0).color(muted));
    }
    shape = shape.child(title_text(look, TextStyle { weight: 500.0, ..title_style(kit) }, ink).truncate().shrink());
    if !occurrence.time.is_all_day() {
        let start = occurrence.time.window(zone).start;
        shape = shape.child(text(when::time(start, zone)).font(detail_style(kit)).color(muted).truncate());
    }
    shape = shape.child(el().grow(1.0));
    if continues.after {
        shape = shape.child(icon(&icons::NEXT, 10.0).color(muted));
    }
    picks::<H>(look.paint(shape, kit.c.bg_base), occurrence, look)
}

/// What a screen reader says of an event: its title, when, the person's answer and its calendar.
fn label(occurrence: &Occurrence, look: &Look, zone: &TimeZone) -> String {
    let mut parts = vec![look.title.clone(), when::range(&occurrence.time, zone)];
    match look.answer {
        Answer::Awaiting => parts.push("awaiting your answer".to_owned()),
        Answer::Maybe => parts.push("maybe".to_owned()),
        Answer::Declined => parts.push("declined".to_owned()),
        Answer::Confirmed => {}
    }
    parts.join(", ")
}

/// `chip`, picking its event when pressed.
fn picks<H: CalendarHost>(chip: El, occurrence: &Occurrence, look: &Look) -> El {
    let id = occurrence.id();
    chip.checked(look.picked)
        .on_press(move |host: &mut H| host.calendar_half_mut().browsing_mut().pick(Some(id.clone())))
}
