//! The week's mail, a bar a day: how much came on each of the last days, today's in the signal's
//! own colours. A day nothing came on keeps its place as a dot, so the week reads as seven days
//! whatever came.

use std::f32::consts::PI;

use ore_core::Timestamp;
use ore_core::glance::{DAYS, Days, Glance};
use ore_ui::{Scheme, display, format, space};
use rune::{Color, El, col, el, row, text};

/// How wide a bar is, which is how tall a day with no mail stands, and how tall the fullest day's.
const BAR: f32 = space::SM + space::XS / 2.0;
const TALLEST: f32 = 9.0 * space::GRID;
/// How wide a day's place is: its bar, and room for its letter under it.
const PLACE: f32 = 3.0 * space::GRID;

/// The chart, read out as one sentence: its bars say nothing a count doesn't.
pub(crate) fn view(glance: &Glance, days: Days, scheme: &Scheme) -> El {
    let fullest = glance.by_day.iter().copied().max().unwrap_or(0);
    let bars = (0..DAYS).map(|at| day(glance.by_day[at], fullest, days[at], at + 1 == DAYS, scheme));
    row().key("overview-week").role("img").label(spoken(glance, days)).gap(space::XS).items_end().children(bars)
}

/// What the chart says, a day at a time: `Mail this week: Saturday 2, Sunday 0, … today 1`.
fn spoken(glance: &Glance, days: Days) -> String {
    let counted = (0..DAYS).map(|at| {
        let named = if at + 1 == DAYS { "today".to_owned() } else { format::weekday(days[at]) };
        format!("{named} {}", glance.by_day[at])
    });
    format!("Mail this week: {}", counted.collect::<Vec<_>>().join(", "))
}

/// One day: its bar, as tall as its share of the `fullest` day's mail, over the letter of its
/// weekday.
fn day(count: usize, fullest: usize, began: Timestamp, is_today: bool, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let share = if fullest == 0 { 0.0 } else { count as f32 / fullest as f32 };
    let height = BAR + (TALLEST - BAR) * share;
    let bar = el().w(BAR).h(height).radius(BAR / 2.0);
    let bar = match (is_today, count) {
        (true, _) => {
            let [top, foot] = scheme.ring;
            bar.linear_gradient(PI, [(0.0, top), (1.0, foot)])
        }
        (false, 0) => bar.fill(quiet(scheme, 0.10)),
        (false, _) => bar.fill(quiet(scheme, 0.26)),
    };
    let letter = text(format::weekday_initial(began)).font(display::eyebrow(k)).color(if is_today {
        k.c.text_base
    } else {
        k.c.text_faint
    });
    let stands = col().h(TALLEST).w(PLACE).items_center().child(el().grow(1.0)).child(bar);
    col().w(PLACE).gap(space::SM).items_center().a11y_hidden().child(stands).child(letter)
}

/// The ink at `alpha`: a bar that isn't today's.
fn quiet(scheme: &Scheme, alpha: f32) -> Color {
    scheme.kit.alpha(scheme.kit.c.text_base, alpha)
}
