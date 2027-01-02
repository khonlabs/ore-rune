//! Events listed under their days, as the schedule, what a search finds and the day beside the month
//! and the year list them: each one's time on that day, a dot of its colour, its title and place,
//! which of its days this is when it takes several, the person's answer, and a button that joins its
//! call by video. And a page of such lines, however many, as the schedule and the search show them
//! ([`page`]), under headings that stay at the top ([`heading`]).

use std::borrow::Cow;
use std::rc::Rc;

use jiff::civil::Date;
use ore_calendar::occurrence::Occurrence;
use ore_ui::{Scheme, icons, space, surface, widgets};
use rune::{El, GrowthSpec, ScrollSpec, Shadow, Tx, col, row, text};
use rune_kit::{ControlSize, Kit};

use crate::chips::{dot, label, title_text};
use crate::details::words;
use crate::look::{Answer, FILL, Look};
use crate::pen::Pen;
use crate::{CalendarHost, actions, when};

/// How wide an event's time is: room for "09:00 – 10:30" and "Until 23:30".
const TIME: f32 = 14.0 * space::GRID;
/// How tall what heads the lines under it is.
pub(crate) const HEADING: f32 = 5.0 * space::GRID;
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
    // Inset, so what a line fills under the pointer stays off the page's edge.
    col().key(key).w_full().h_full().px(space::SM).pb(space::LG).scroll(ScrollSpec::default()).child(lines)
}

/// What heads the lines of a [`page`] under it: `says`, from where the page's title starts, on the
/// page's own ground, so the lines go under it as it stays at the top, a hairline then between them.
pub(crate) fn heading(scheme: &Scheme, says: impl Into<String>) -> El {
    let k = &scheme.kit;
    row()
        .w_full()
        .h(HEADING)
        .px(space::MD)
        .center_y()
        .fill(scheme.page())
        .stuck_shadow(Shadow { y: surface::LINE, color: surface::hairline(k), ..Shadow::default() })
        .child(text(says.into()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
}

/// `occurrence` listed under `day` on a [`page`]. Its handler is the page's.
pub(crate) fn on_page<H: CalendarHost>(pen: &Pen<H>, occurrence: &Occurrence, day: Date) -> El {
    event(pen, occurrence, day).max_w(MEASURE).mx(space::SM)
}

/// How tall `occurrence` is listed: its title's line, and its place's under it.
pub(crate) fn event_height(occurrence: &Occurrence, k: &Kit) -> f32 {
    let place = if place(occurrence).is_empty() { 0.0 } else { PLACE_GAP + k.ty.small.line_height };
    line_height(k) + place
}

/// How tall a line of a title alone is.
pub(crate) fn line_height(k: &Kit) -> f32 {
    k.ty.ui.line_height + 2.0 * space::SM
}

/// `content` level with the title of the event it stands beside.
pub(crate) fn beside_title(content: El, k: &Kit) -> El {
    row().h(line_height(k)).center_y().child(content)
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
    let said = |words: String| text(words).font(small).color(quiet).truncate();
    let mut words =
        col().grow(1.0).min_w(0.0).py(space::SM).gap(PLACE_GAP).child(title_text(look, line, look.ink(k), 1));
    let place = place(occurrence);
    if !place.is_empty() {
        words = words.child(text(place.to_owned()).font(small).color(quiet).truncate());
    }
    let mut listed = row()
        .items_start()
        .gap(space::SM)
        .px(space::SM)
        .radius(k.radius.sm)
        .role("button")
        .label(label(occurrence, look, pen.zone))
        .child(beside_title(said(when::on_day(&occurrence.time, day, pen.zone)), k).w(TIME))
        .child(beside_title(dot(look), k))
        .child(words)
        .children(when::which_day(&occurrence.time, day, pen.zone).map(|which| beside_title(said(which), k)))
        .children(answer(look.answer).map(|answer| beside_title(said(answer.to_owned()), k)))
        .children(join::<H>(occurrence, look, k).map(|join| beside_title(join, k)));
    if look.picked {
        listed = listed.fill(look.tint.alpha(FILL));
    }
    k.interactive(listed.checked(look.picked))
}

/// The button that joins `occurrence`'s call by video, while it has one the person may read.
fn join<H: CalendarHost>(occurrence: &Occurrence, look: &Look, k: &Kit) -> Option<El> {
    let call =
        occurrence.event.conference.as_ref().filter(|call| look.may.see_details && call.video_link().is_some())?;
    let id = occurrence.id();
    let button = widgets::quiet_button(&icons::VIDEO, words::join(call)).control_size(ControlSize::Small).on_press(
        move |host: &mut H, tx: &mut Tx| {
            actions::join(host, &id, tx);
        },
    );
    Some(button.build(k).key("join"))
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
