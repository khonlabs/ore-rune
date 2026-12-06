//! The day and week views: a column per day under its header, the all-day events in a lane across
//! the top, and the timed ones on a scrolling ruler of 24 hours, side by side where they overlap.

mod hours;

use std::collections::HashMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::event::{EventId, WorkPlace};
use ore_calendar::layout::{SpanPlaced, days_of, place_spans, span_items};
use ore_calendar::occurrence::Occurrence;
use ore_calendar::time::{start_of, zone_named};
use ore_ui::{Scheme, icons, space};
use rune::{El, Icon, col, el, icon, row, text};
use rune_kit::{IconButton, IconButtonVariant};

use crate::chips::{self, BAR, Continues, GAP, LANE};
use crate::drawn::Drawn;
use crate::header::show;
use crate::look::Look;
use crate::{CalendarHost, Kind, when};

/// The ruler of hours beside the days, and the all-day lane's name.
const GUTTER: f32 = 56.0;
/// The header over each day's column: its weekday and date, and where the person works.
const DAY_HEADER: f32 = 48.0;
/// A day's number, in a circle on today.
const DAY_NUMBER: f32 = 24.0;
/// All-day lanes shown before the rest fold into "+N".
const FOLDED_LANES: usize = 3;

/// The day or week page.
pub(crate) fn view<H: CalendarHost>(host: &H, scheme: &Scheme) -> El {
    let half = host.calendar_half();
    let choices = host.calendar_choices();
    let drawn = half.drawn(host.calendars(), choices.declined);
    let second =
        choices.second_zone.as_deref().and_then(zone_named).filter(|zone| zone.iana_name() != half.zone().iana_name());
    let gutter = if second.is_some() { 2.0 * GUTTER } else { GUTTER };
    let top = col()
        .w_full()
        .border_sides([0.0, 0.0, 0.5, 0.0], scheme.kit.c.border_muted)
        .child(day_headers(host, &drawn.places, second.as_ref(), gutter, scheme))
        .children(all_day_lane(host, &drawn, gutter, scheme));
    col().key("time-grid").w_full().h_full().min_h(0.0).child(top).child(hours::view(
        host,
        &drawn,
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
    let mut headers = row().key("day-headers").w_full().child(names);
    for (day, place) in page.days().iter().zip(places) {
        headers = headers.child(day_header::<H>(*day, *day == browsing.today(), place.as_ref(), scheme));
    }
    headers
}

/// One day's header.
fn day_header<H: CalendarHost>(day: Date, today: bool, place: Option<&WorkPlace>, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let date = row()
        .gap(space::XS)
        .center_y()
        .child(text(when::short_weekday(day)).font(k.ty.ui).color(k.c.text_muted))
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
        .label(when::weekday_and_date(day))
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

/// A day's number, in a circle of the signal colour on today: the calendar's "now".
pub(crate) fn day_number(day: Date, today: bool, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let number = text(day.day().to_string()).font(if today { k.ty.ui_medium } else { k.ty.ui }).color(if today {
        k.c.white
    } else {
        k.c.text_base
    });
    let circle = row().h(DAY_NUMBER).min_w(DAY_NUMBER).px(space::XS).center().radius(DAY_NUMBER / 2.0).child(number);
    if today { circle.fill(scheme.signal) } else { circle }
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
    row()
        .min_w(0.0)
        .shrink()
        .gap(space::XS)
        .center_y()
        .px(space::XS)
        .child(icon(mark, 12.0).color(k.c.text_muted))
        .child(text(name).font(k.ty.small).color(k.c.text_muted).truncate())
}

/// All-day events, and timed ones a day or longer, as bars across their days. Past three lanes
/// the rest fold away into "+N" on each day, until the lane is opened. None while there are no
/// such events.
fn all_day_lane<H: CalendarHost>(host: &H, drawn: &Drawn, gutter: f32, scheme: &Scheme) -> Option<El> {
    let half = host.calendar_half();
    let zone = half.zone();
    let page = half.browsing().page();
    let placed = place_spans(span_items(&drawn.spanning, page.days(), zone));
    let lanes = placed.iter().map(|bar| bar.lane + 1).max()?;
    let folds = lanes > FOLDED_LANES && !half.all_lanes;
    // One lane gives way to the counts while the rest are folded.
    let open_lanes = if folds { FOLDED_LANES - 1 } else { lanes };
    let shown_lanes = if folds { FOLDED_LANES } else { lanes };
    let by_id: HashMap<EventId, &Occurrence> =
        drawn.spanning.iter().map(|occurrence| (occurrence.id(), occurrence)).collect();
    let days = page.days().len();
    let mut area = el().key("all-day").grow(1.0).min_w(0.0).h(shown_lanes as f32 * LANE + GAP);
    for bar in placed.iter().filter(|bar| bar.lane < open_lanes) {
        let Some(occurrence) = by_id.get(&bar.id) else { continue };
        let (first, last) = days_of(&occurrence.time, zone);
        let continues = Continues { before: first < page.days()[bar.first], after: last > page.days()[bar.last] };
        let look = Look::new(
            occurrence,
            host.calendars(),
            zone,
            half.now(),
            half.browsing().picked() == Some(&bar.id),
            scheme.kit.dark,
        );
        let chip = chips::bar::<H>(occurrence, &look, continues, zone, scheme).key(when::event_key(&bar.id));
        area = area.child(across(bar.first, bar.last + 1 - bar.first, days, bar.lane as f32 * LANE + GAP, chip));
    }
    if folds {
        for column in 0..days {
            let hidden = folded(&placed, open_lanes, column);
            if hidden > 0 {
                let count = more::<H>(hidden, page.days()[column], scheme);
                area = area.child(across(column, 1, days, open_lanes as f32 * LANE + GAP, count));
            }
        }
    }
    Some(row().w_full().child(lane_gutter::<H>(lanes, half.all_lanes, gutter, scheme)).child(area))
}

/// How many of the bars on day `column` lie in the lanes folded away, from `open_lanes` on.
fn folded(placed: &[SpanPlaced], open_lanes: usize, column: usize) -> usize {
    placed.iter().filter(|bar| bar.lane >= open_lanes && bar.first <= column && bar.last >= column).count()
}

/// `chip` over `span` of `days` equal columns from `first`, `top` points down: a row across the
/// whole width, so the columns are fractions of it, whatever its width.
fn across(first: usize, span: usize, days: usize, top: f32, chip: El) -> El {
    let fraction = |columns: usize| columns as f32 / days.max(1) as f32;
    row()
        .pin(Some(0.0), Some(top), Some(0.0), None)
        .h(BAR)
        .child(el().w_frac(fraction(first)))
        .child(row().w_frac(fraction(span)).px(GAP).child(chip))
}

/// "+N": the bars of a day folded away, which opens the lane.
fn more<H: CalendarHost>(hidden: usize, day: Date, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let count = row()
        .key(format!("more-{day}"))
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
