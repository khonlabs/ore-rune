//! The day and week views: a column per day under its header, the all-day events in a lane across
//! the top, and the timed ones on a scrolling ruler of 24 hours, side by side where they overlap.
//! In a week, the bars of the all-day lane move across its days by dragging them, or a copy of one
//! with ⌥ held. A press on the lane's empty days places a new event of a whole day there, and a
//! drag across them draws one over every day it crosses.

mod hours;

pub(crate) use hours::{show_minutes, show_now, zoom};

use std::rc::Rc;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::draft::work_place_title;
use ore_calendar::event::{EventId, WorkPlace};
use ore_calendar::layout::{MonthRow, SpanItem, is_spanning, place_month_row, span_items};
use ore_calendar::time::{EventTime, start_of, zone_named};
use ore_ui::{Scheme, icons, space, widgets};
use rune::{El, ScrollSpec, Tx, col, el, icon, memo, row, text};

use crate::chips::{GAP, LANE};
use crate::day::day_number;
use crate::dragging::{self, Grip, Spot};
use crate::drawn::Drawn;
use crate::header::show_on;
use crate::lanes::{self, Lanes, places};
use crate::pen::Pen;
use crate::place::Place;
use crate::{CalendarHalf, CalendarHost, Kind, when};

/// The ruler of hours beside the days, and the all-day lane's name.
const GUTTER: f32 = 56.0;
/// The header over each day's column: its weekday and date, and where the person works.
const DAY_HEADER: f32 = 48.0;
/// A day this wide has room for its weekday's short name beside its number, and a narrower one for
/// the initial.
const WEEKDAY_BESIDE_NUMBER: f32 = 8.0 * space::GRID;
/// What the key of a ghost lifted over the all-day lane says of it.
const LANE_NAME: &str = "all-day";
/// All-day lanes shown before the rest fold into "+N".
const FOLDED_LANES: usize = 3;
/// All-day lanes in sight once they are opened: more of them scroll, to leave the hours room.
const OPEN_LANES: usize = 8;

/// The day or week page.
pub(crate) fn view<H: CalendarHost>(host: &H, drawn: &Drawn, scheme: &Scheme) -> El {
    let half = host.calendar_half();
    let choices = host.calendar_choices();
    let second =
        choices.second_zone.as_deref().and_then(zone_named).filter(|zone| zone.iana_name() != half.zone().iana_name());
    let gutter = if second.is_some() { 2.0 * GUTTER } else { GUTTER };
    let top = col()
        .w_full()
        .border_sides([0.0, 0.0, 0.5, 0.0], scheme.kit.c.border_muted)
        .child(day_headers(host, &drawn.places, second.as_ref(), gutter, scheme))
        .children(all_day_lane(host, drawn, gutter, scheme));
    col().key("time-grid").w_full().h_full().min_h(0.0).child(top).child(hours::view(
        host,
        drawn,
        second.as_ref(),
        scheme,
    ))
}

/// Where the day or the week draws event `id` of `drawn` first: its bar in the all-day lane, or its
/// block down the hours of the first of its days.
pub(crate) fn place(half: &CalendarHalf, drawn: &Drawn, id: &EventId) -> Option<Place> {
    let time = &drawn.find(id)?.time;
    if !is_spanning(time, half.zone()) {
        return hours::place(half, id, time);
    }
    let bars = AllDay::new(half, drawn);
    places(&bars.layout, half.browsing().page().days()).find(|(bar, _)| bar == id).map(|(_, place)| place)
}

/// Where the day or the week lifts the ghost of an event at `time` first.
pub(crate) fn ghost_place(half: &CalendarHalf, time: &EventTime) -> Option<Place> {
    match is_spanning(time, half.zone()) {
        true => lanes::ghost_place(LANE_NAME, half.browsing().page().days(), time, half.zone()),
        false => hours::ghost_place(half, time),
    }
}

/// Each day's weekday and date over its column, today's in a filled circle, and where the person
/// works that day. A press shows the day on its own.
fn day_headers<H: CalendarHost>(
    host: &H,
    places: &[Option<WorkPlace>],
    second: Option<&TimeZone>,
    gutter: f32,
    scheme: &Scheme,
) -> El {
    let k = &scheme.kit;
    let half = host.calendar_half();
    let browsing = half.browsing();
    let page = browsing.page();
    // With a second zone, each ruler is named by its zone's abbreviation, the grid's own nearest.
    let mut names = row().w(gutter).h(DAY_HEADER).items_end().pb(space::XS);
    if let Some(second) = second {
        let at = start_of(page.first(), half.zone());
        for zone in [second, half.zone()] {
            let name = zone.to_offset_info(at).abbreviation().to_owned();
            names = names.child(
                row()
                    .w(GUTTER)
                    .justify_end()
                    .pr(space::SM)
                    .help(zone.iana_name().unwrap_or(&name).to_owned())
                    .child(text(name).font(k.ty.small).color(k.c.text_muted).truncate()),
            );
        }
    }
    let weekday = if day_width(half) < WEEKDAY_BESIDE_NUMBER { when::narrow_weekday } else { when::short_weekday };
    let mut headers = row().key("day-headers").w_full().child(names);
    for (day, place) in page.days().iter().zip(places) {
        headers = headers.child(day_header::<H>(*day, weekday(*day), *day == browsing.today(), place.as_ref(), scheme));
    }
    headers
}

/// One day's header, `weekday` as it has room to say it.
fn day_header<H: CalendarHost>(
    day: Date,
    weekday: String,
    today: bool,
    place: Option<&WorkPlace>,
    scheme: &Scheme,
) -> El {
    let k = &scheme.kit;
    let date = row()
        .gap(space::XS)
        .center_y()
        .child(text(weekday).font(k.ty.ui).color(k.c.text_muted))
        .child(day_number(day, today, scheme));
    let mut said = when::spoken_day(day, today);
    if let Some(place) = place {
        said = format!("{said}, {}", work_place_title(place));
    }
    let mut header = col()
        .key(format!("day-{day}"))
        .grow(1.0)
        .min_w(0.0)
        .h(DAY_HEADER)
        .pt(space::SM)
        .gap(2.0)
        .items_center()
        .role("button")
        .label(said)
        .help(format!("Show {}", when::weekday_and_date(day)))
        .child(date);
    if let Some(place) = place {
        header = header.child(work_place(place, scheme));
    }
    k.interactive(header).radius(k.radius.md).on_press(move |host: &mut H| show_on(host, Kind::Day, day))
}

/// Where the person works on a day: home, an office, or elsewhere.
fn work_place(place: &WorkPlace, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let mark = match place {
        WorkPlace::Home => &icons::HOME,
        WorkPlace::Office { .. } => &icons::OFFICE,
        WorkPlace::Elsewhere { .. } => &icons::PLACE,
    };
    // As wide as its day, the name cut short in a narrow one rather than running into the next.
    row()
        .w_full()
        .min_w(0.0)
        .justify_center()
        .gap(space::XS)
        .center_y()
        .px(space::XS)
        .child(icon(mark, 12.0).color(k.c.text_muted))
        .child(text(work_place_title(place)).font(k.ty.small).color(k.c.text_muted).truncate())
}

/// How wide one of the page's days is, in points: as the grid was last laid out, or as wide as a
/// day usually is before then.
fn day_width(half: &CalendarHalf) -> f32 {
    let days = half.browsing().page().days().len().max(1) as f32;
    half.seen.days_width.get().map_or(200.0, |width| width / days)
}

/// How the page's all-day events are laid out, and its timed ones a day or longer: as bars across
/// their days. A day of more than fit folds the rest away into "+N", until the lanes are opened.
struct AllDay<'a> {
    /// The most bars any day has.
    most: usize,
    /// How many lanes the bars show in: one at least.
    lanes: usize,
    layout: MonthRow<'a>,
}

impl<'a> AllDay<'a> {
    fn new(half: &CalendarHalf, drawn: &'a Drawn) -> Self {
        let days = half.browsing().page().days();
        let spans = span_items(drawn.spanning(), days, half.zone());
        let most = (0..days.len()).map(|column| bars_on(&spans, column)).max().unwrap_or(0);
        let lanes = if half.all_lanes { most } else { most.min(FOLDED_LANES) }.max(1);
        Self { most, lanes, layout: place_month_row(spans, &vec![Vec::new(); days.len()], lanes) }
    }
}

/// The all-day lane ([`AllDay`]), and in it the bar a drag would land, or the quick editor's; it
/// scrolls once it is opened and there are more bars than fit. While there is a calendar to put new
/// events on, it is there to draw them in though there are no bars; else there is none then.
fn all_day_lane<H: CalendarHost>(host: &H, drawn: &Drawn, gutter: f32, scheme: &Scheme) -> Option<El> {
    let pen = Pen::new(host, scheme);
    let half = pen.half;
    let days = half.browsing().page().days();
    let AllDay { most, lanes: count, layout } = AllDay::new(half, drawn);
    let draws = pen.store.default_calendar().is_some();
    if most == 0 && !draws {
        half.seen.all_day.set(None);
        return None;
    }
    let tall = |lanes: usize| lanes as f32 * LANE + GAP;
    let mut area = el().key("all-day-bars").w_full().h(tall(count));
    if draws {
        let (days, width) = (days.to_vec(), day_width(half));
        area = dragging::draggable(area, move |_: &H, drag| {
            let column = ((drag.x / width).floor().max(0.0) as usize).min(days.len() - 1);
            Grip::Empty(Spot::Day(days[column]))
        });
    }
    let lanes = Lanes {
        pen: &pen,
        name: LANE_NAME.to_owned(),
        days,
        top: GAP,
        count,
        line_width: None,
        more: |hidden| format!("+{hidden}"),
        show_more: |host: &mut H, _| host.calendar_half_mut().all_lanes = true,
    };
    let ghost = half.ghost(drawn, pen.store).filter(|ghost| is_spanning(&ghost.time, pen.zone));
    let bars = memo("all-day-events", (pen.draws(drawn.spanning()), days, count), || lanes.events(&layout));
    let ghost = ghost.as_ref().and_then(|ghost| lanes.ghost(ghost, || layout));
    let area = area.child(bars).children(ghost);
    let seen = Rc::clone(&half.seen);
    let lane = col()
        .key("all-day")
        .grow(1.0)
        .min_w(0.0)
        .h(tall(count.min(OPEN_LANES)))
        .scroll(ScrollSpec::default())
        .on_layout_any(move |rect, _: &mut Tx| seen.all_day.set(Some(rect)))
        .child(area);
    Some(row().w_full().child(lane_gutter::<H>(most, half.all_lanes, gutter, scheme)).child(lane))
}

/// How many of `spans` run over day `column`.
fn bars_on(spans: &[SpanItem], column: usize) -> usize {
    spans.iter().filter(|span| (span.first..=span.last).contains(&column)).count()
}

/// "all-day", and the button folding the lanes away again, or opening them, when there are more
/// than fit folded.
fn lane_gutter<H: CalendarHost>(lanes: usize, open: bool, gutter: f32, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let mut side = col()
        .w(gutter)
        .items_end()
        .pr(space::SM)
        .child(row().h(LANE).center_y().child(text("all-day").font(k.ty.small).color(k.c.text_muted)));
    if lanes > FOLDED_LANES {
        let (mark, help) = if open {
            (&icons::FOLD, "Show Fewer All-Day Events")
        } else {
            (&icons::UNFOLD, "Show All All-Day Events")
        };
        side = side.child(
            widgets::quiet_button(mark, help)
                .on_press(|host: &mut H| {
                    let half = host.calendar_half_mut();
                    half.all_lanes = !half.all_lanes;
                })
                .build(k)
                .key("all-day-lanes"),
        );
    }
    side
}

#[cfg(test)]
mod tests;
