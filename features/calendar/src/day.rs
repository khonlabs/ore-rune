//! How the views head a day: its number, in a circle of the signal colour on today, the
//! calendar's "now".

use jiff::civil::Date;
use ore_ui::{Scheme, space};
use rune::{Align, Color, El, text};

/// The height of a day's number, and the side of today's circle.
pub(crate) const DAY_NUMBER: f32 = 24.0;

/// `day`'s number, today's in a filled circle.
pub(crate) fn day_number(day: Date, today: bool, scheme: &Scheme) -> El {
    numbered(day.day().to_string(), today, scheme.kit.c.text_base, scheme)
}

/// `day`'s number, with its month's short name on the first of a month ("1 Nov"), as a month's
/// days are numbered, so the months meeting in its first and last weeks are told apart. One of
/// the months either side is not `in_month`, and quieter.
pub(crate) fn month_day_number(day: Date, today: bool, in_month: bool, scheme: &Scheme) -> El {
    let words = if day.day() == 1 { day.strftime("%-d %b").to_string() } else { day.day().to_string() };
    let c = &scheme.kit.c;
    numbered(words, today, if in_month { c.text_base } else { c.text_faint }, scheme)
}

/// `words` as a day's number, in `ink`; in a circle on today, stretched into a pill where they
/// need more room than a circle has.
fn numbered(words: String, today: bool, ink: Color, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let (font, color) = if today { (k.ty.ui_medium, k.c.white) } else { (k.ty.ui, ink) };
    let number = text(words)
        .font(font)
        .color(color)
        .align(Align::Center)
        .align_y(Align::Center)
        .h(DAY_NUMBER)
        .min_w(DAY_NUMBER)
        .px(space::XS)
        .radius(DAY_NUMBER / 2.0);
    if today { number.fill(scheme.signal) } else { number }
}
