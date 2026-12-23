//! The day and week views: a column per day under its header, the all-day events in a lane across
//! the top, and the timed ones on a scrolling ruler of 24 hours, side by side where they overlap.
//! In a week, the bars of the all-day lane move across its days by dragging them, or a copy of one
//! with ⌥ held. A press on the lane's empty days places a new event of a whole day there, and a
//! drag across them draws one over every day it crosses.

mod hours;

pub(crate) use hours::{show_now, zoom};

use std::collections::HashMap;
use std::rc::Rc;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::event::{EventId, WorkPlace};
use ore_calendar::layout::{SpanPlaced, days_of, place_spans, span_items};
use ore_calendar::occurrence::Occurrence;
use ore_calendar::time::{start_of, zone_named};
use ore_ui::{Scheme, icons, space};
use rune::{El, Icon, Tx, col, el, icon, row, text};
use rune_kit::{IconButton, IconButtonVariant};

use crate::chips::{self, BAR, Continues, GAP, LANE, across};
use crate::day::day_number;
use crate::details::Hang;
use crate::dragging::{self, Grip, Scale, Spot};
use crate::drawn::Drawn;
use crate::header::show;
use crate::look::{Look, faded_before};
use crate::{CalendarHalf, CalendarHost, Kind, actions, when};

/// The ruler of hours beside the days, and the all-day lane's name.
const GUTTER: f32 = 56.0;
/// The header over each day's column: its weekday and date, and where the person works.
const DAY_HEADER: f32 = 48.0;
/// A day this wide has room for its weekday's short name beside its number, and a narrower one for
/// the initial.
const WEEKDAY_BESIDE_NUMBER: f32 = 8.0 * space::GRID;
/// All-day lanes shown before the rest fold into "+N".
const FOLDED_LANES: usize = 3;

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
    let mut header = col()
        .key(format!("day-{day}"))
        .grow(1.0)
        .min_w(0.0)
        .h(DAY_HEADER)
        .pt(space::SM)
        .gap(2.0)
        .items_center()
        .role("button")
        .label(when::spoken_day(day, today))
        .help(format!("Show {}", when::weekday_and_date(day)))
        .child(date);
    if let Some(place) = place {
        header = header.child(work_place(place, scheme));
    }
    k.interactive(header).radius(k.radius.md).on_press(move |host: &mut H| {
        show(host, Kind::Day);
        host.calendar_half_mut().browsing_mut().go_to(day);
    })
}

/// Where the person works on a day: home, an office, or elsewhere.
fn work_place(place: &WorkPlace, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let named = |label: &Option<String>, otherwise: &str| {
        label.as_deref().map(str::trim).filter(|label| !label.is_empty()).unwrap_or(otherwise).to_owned()
    };
    let (mark, name): (&'static Icon, String) = match place {
        WorkPlace::Home => (&icons::HOME, "Home".to_owned()),
        WorkPlace::Office { label } => (&icons::OFFICE, named(label, "Office")),
        WorkPlace::Elsewhere { label } => (&icons::PLACE, named(label, "Elsewhere")),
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
        .child(text(name).font(k.ty.small).color(k.c.text_muted).truncate())
}

/// How wide one of the page's days is, in points: as the grid was last laid out, or as wide as a
/// day usually is before then.
fn day_width(half: &CalendarHalf) -> f32 {
    let days = half.browsing().page().days().len().max(1) as f32;
    half.seen.days_width.get().map_or(200.0, |width| width / days)
}

/// All-day events, and timed ones a day or longer, as bars across their days, and the bar a drag
/// would land, or the quick editor's. Past three lanes the rest fold away into "+N" on each day,
/// until the lane is opened. One lane at least, to draw new events of whole days in, while there is
/// a calendar to put them on; else none while there are no such events.
fn all_day_lane<H: CalendarHost>(host: &H, drawn: &Drawn, gutter: f32, scheme: &Scheme) -> Option<El> {
    let half = host.calendar_half();
    let (zone, store) = (half.zone(), host.calendars());
    let page = half.browsing().page();
    let placed = place_spans(span_items(&drawn.spanning, page.days(), zone));
    let draws = store.default_calendar().is_some();
    let Some(lanes) = placed.iter().map(|bar| bar.lane + 1).max().or(draws.then_some(1)) else {
        half.seen.all_day.set(None);
        return None;
    };
    // Bars cross the days of a week; a day's page has none to cross to, but its hours.
    let across_days = if page.days().len() > 1 { day_width(half) } else { 0.0 };
    let drag = Scale { day: across_days, week: 0.0, hour: 0.0 };
    let folds = lanes > FOLDED_LANES && !half.all_lanes;
    // One lane gives way to the counts while the rest are folded.
    let open_lanes = if folds { FOLDED_LANES - 1 } else { lanes };
    let shown_lanes = if folds { FOLDED_LANES } else { lanes };
    let by_id: HashMap<EventId, &Occurrence> =
        drawn.spanning.iter().map(|occurrence| (occurrence.id(), occurrence)).collect();
    let days = page.days().len();
    let top = |lane: usize| lane as f32 * LANE + GAP;
    let seen = Rc::clone(&half.seen);
    let mut area = el()
        .key("all-day")
        .grow(1.0)
        .min_w(0.0)
        .h(shown_lanes as f32 * LANE + GAP)
        .on_layout_any(move |rect, _: &mut Tx| seen.all_day.set(Some(rect)));
    if draws {
        let (days, width) = (page.days().to_vec(), day_width(half));
        let spot = move |drag: &rune::Drag| {
            let column = ((drag.x / width).floor().max(0.0) as usize).min(days.len() - 1);
            Spot::Day(days[column])
        };
        let scale = Scale { day: across_days, week: 0.0, hour: 0.0 };
        area = dragging::draggable::<H>(area, scale, move |drag| Grip::Empty(spot(drag)));
    }
    // The lane of the bar being dragged, where its ghost runs.
    let mut held_lane = 0;
    for bar in placed.iter().filter(|bar| bar.lane < open_lanes) {
        let Some(occurrence) = by_id.get(&bar.id) else { continue };
        let continues = continues(occurrence, page.days(), [bar.first, bar.last], zone);
        let picked = half.browsing().picked() == Some(&bar.id);
        let look = Look::new(occurrence, store, zone, faded_before(host), picked, scheme);
        let mut chip = chips::bar::<H>(occurrence, &look, continues, store, zone, scheme);
        if actions::may_move(occurrence, store) {
            chip = dragging::movable::<H>(chip, drag, bar.id.clone(), actions::may_copy(occurrence, store));
        }
        if half.dragging.holds(&bar.id) {
            chip = dragging::held(chip);
            held_lane = bar.lane;
        }
        let columns = [bar.first, bar.last + 1 - bar.first, days];
        let key = when::event_key(&bar.id);
        half.drew(&bar.id, &key, Hang::Under);
        area = area.child(across(key, columns, top(bar.lane), chip));
    }
    let ghost = half.ghost(drawn, store);
    if let Some(ghost) = &ghost
        && let Some(span) = span_items(std::slice::from_ref(ghost), page.days(), zone).first()
    {
        let continues = continues(ghost, page.days(), [span.first, span.last], zone);
        let look = Look::new(ghost, store, zone, faded_before(host), true, scheme);
        let chip = chips::lifted(chips::bar_shape(ghost, &look, continues, zone, scheme), &scheme.kit);
        let columns = [span.first, span.last + 1 - span.first, days];
        let key = "lifted-all-day";
        half.drew_ghost(key, Hang::Under);
        area = area.child(across(key.to_owned(), columns, top(held_lane), chip));
    }
    if folds {
        for column in 0..days {
            let hidden = folded(&placed, open_lanes, column);
            if hidden > 0 {
                let day = page.days()[column];
                let count = more::<H>(hidden, day, scheme);
                area =
                    area.child(across(format!("more-{day}"), [column, 1, days], open_lanes as f32 * LANE + GAP, count));
            }
        }
    }
    Some(row().w_full().child(lane_gutter::<H>(lanes, half.all_lanes, gutter, scheme)).child(area))
}

/// Whether `occurrence`, drawn over the page's `days` from column `first` to `last`, carries on
/// before or after them.
fn continues(occurrence: &Occurrence, days: &[Date], [first, last]: [usize; 2], zone: &TimeZone) -> Continues {
    let (from, to) = days_of(&occurrence.time, zone);
    Continues { before: from < days[first], after: to > days[last] }
}

/// How many of the bars on day `column` lie in the lanes folded away, from `open_lanes` on.
fn folded(placed: &[SpanPlaced], open_lanes: usize, column: usize) -> usize {
    placed.iter().filter(|bar| bar.lane >= open_lanes && bar.first <= column && bar.last >= column).count()
}

/// "+N": the bars of a day folded away, which opens the lane.
fn more<H: CalendarHost>(hidden: usize, day: Date, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let count = row()
        .w_full()
        .h(BAR)
        .px(space::XS)
        .center_y()
        .role("button")
        .label(format!("{hidden} more on {}", when::weekday_and_date(day)))
        .child(text(format!("+{hidden}")).font(k.ty.small_medium).color(k.c.text_muted));
    k.interactive(count).radius(k.radius.sm).on_press(|host: &mut H| host.calendar_half_mut().all_lanes = true)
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
            IconButton::new(mark)
                .variant(IconButtonVariant::GhostMuted)
                .label(help)
                .help(help)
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
