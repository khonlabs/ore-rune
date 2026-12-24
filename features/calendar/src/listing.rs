//! Events listed under their days, as the schedule, what a search finds and the day beside the month
//! and the year list them: each one's time on that day, a dot of its colour, its title and place, a
//! mark for a call to join by video, and the person's answer. And a page of such lines, however many,
//! as the schedule and the search show them ([`page`]).

use std::borrow::Cow;
use std::rc::Rc;

use jiff::civil::Date;
use ore_calendar::occurrence::Occurrence;
use ore_ui::{Scheme, icons, space};
use rune::{El, GrowthSpec, ScrollSpec, col, icon, row, text};
use rune_kit::Kit;

use crate::chips::{dot, label, title_text};
use crate::look::{Answer, FILL};
use crate::pen::Pen;
use crate::{CalendarHost, when};

/// How wide an event's time is: room for "09:00 – 10:30" and "Until 23:30".
const TIME: f32 = 14.0 * space::GRID;
/// The mark of a call to join by video.
const VIDEO: f32 = 14.0;
/// How wide an event's line on a [`page`] grows: room for its time, title, place and answer
/// together, which a wide window would otherwise pull apart.
pub(crate) const MEASURE: f32 = 90.0 * space::GRID;
/// Between an event's title and its place, under it.
const PLACE_GAP: f32 = 2.0;
/// About how tall a line of a [`page`] is that can't tell, until it is built.
const USUAL_LINE: f32 = 4.5 * space::GRID;

/// A line of a [`page`].
pub(crate) trait Line: 'static {
    /// Its key, no other line's on the page.
    fn key(&self) -> String;
    /// Whether it stays at the top while the lines after it scroll under, until the next that does
    /// pushes it away.
    fn is_heading(&self) -> bool;
    /// How tall it is drawn, where that is known before it is built: scrolled far in one go, the
    /// page then stops where it should, and nothing on it shifts as the lines passed over are built.
    fn height(&self, k: &Kit) -> Option<f32>;
    fn draw<H: CalendarHost>(&self, host: &H, scheme: &Scheme) -> El;
}

/// A page of `lines` that scrolls, keyed `key`: each is built as it comes near what shows.
pub(crate) fn page<H: CalendarHost>(key: String, lines: Vec<impl Line>, scheme: &Scheme) -> El {
    let headings: Vec<usize> = lines.iter().enumerate().filter(|(_, line)| line.is_heading()).map(|(n, _)| n).collect();
    let heights: Vec<Option<f32>> = lines.iter().map(|line| line.height(&scheme.kit)).collect();
    let (count, lines, scheme) = (lines.len(), Rc::new(lines), scheme.clone());
    let keys = Rc::clone(&lines);
    let lines = col()
        .key("lines")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            USUAL_LINE,
            move |_: &H, n| Cow::Owned(keys[n].key()),
            // Its words keep to the line's width as the page makes room for what opens beside it.
            move |host: &H, n| lines[n].draw(host, &scheme).animate_layout(),
        )
        .virtual_row_estimates(move |_: &H, n| heights[n])
        .virtual_sticky_headers(headings);
    // Inset, so the headings' tiles stay off the page's edge.
    col().key(key).w_full().h_full().px(space::XS).pb(space::LG).scroll(ScrollSpec::default()).child(lines)
}

/// `occurrence` listed under `day` on a [`page`]. Its handler is the page's.
pub(crate) fn on_page<H: CalendarHost>(pen: &Pen<H>, occurrence: &Occurrence, day: Date) -> El {
    event(pen, occurrence, day).max_w(MEASURE).mx(space::SM)
}

/// How tall `occurrence` is listed: its title's line, and its place's under it.
pub(crate) fn event_height(occurrence: &Occurrence, k: &Kit) -> f32 {
    let place = if place(occurrence).is_empty() { 0.0 } else { PLACE_GAP + k.ty.small.line_height };
    k.ty.ui.line_height + place + 2.0 * space::SM
}

/// Where `occurrence` is, as it is listed: empty when it doesn't say.
fn place(occurrence: &Occurrence) -> &str {
    occurrence.event.location.trim()
}

/// `occurrence` listed under `day`, one of its days. Its handler is the list's.
pub(crate) fn event<H: CalendarHost>(pen: &Pen<H>, occurrence: &Occurrence, day: Date) -> El {
    let (k, look) = (&pen.scheme.kit, &pen.look(occurrence));
    let (line, small) = (k.ty.ui, k.ty.small);
    let quiet = look.quiet_ink(k);
    // The time and the dot sit on the title's first line.
    let beside_title = |height: f32| (line.line_height - height).max(0.0) / 2.0;
    let mut words = col().grow(1.0).min_w(0.0).gap(PLACE_GAP).child(title_text(look, line, look.ink(k), 1));
    let place = place(occurrence);
    if !place.is_empty() {
        words = words.child(text(place.to_owned()).font(small).color(quiet).truncate());
    }
    let mut listed = row()
        .items_start()
        .gap(space::SM)
        .padding(space::SM)
        .radius(k.radius.sm)
        .role("button")
        .label(label(occurrence, look, pen.zone))
        .child(
            text(when::on_day(&occurrence.time, day, pen.zone))
                .font(small)
                .color(quiet)
                .w(TIME)
                .truncate()
                .mt(beside_title(small.line_height)),
        )
        .child(dot(look).mt(beside_title(space::SM)))
        .child(words);
    if occurrence.event.conference.as_ref().and_then(|call| call.video_link()).is_some() {
        let mark = icon(&icons::VIDEO, VIDEO).color(quiet).help("Video call");
        listed = listed.child(mark.mt(beside_title(VIDEO)));
    }
    if let Some(answer) = answer(look.answer) {
        listed = listed.child(text(answer).font(small).color(quiet).mt(beside_title(small.line_height)));
    }
    if look.picked {
        listed = listed.fill(look.tint.alpha(FILL));
    }
    k.interactive(listed.checked(look.picked))
}

/// What a list says of the person's answer, when there is one to say.
fn answer(answer: Answer) -> Option<&'static str> {
    match answer {
        Answer::Awaiting => Some("Awaiting answer"),
        Answer::Maybe => Some("Maybe"),
        Answer::Declined => Some("Declined"),
        Answer::Confirmed => None,
    }
}

#[cfg(test)]
mod tests;
