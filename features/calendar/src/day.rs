//! How the views head a day: its number, in a circle of the signal colour on today, the
//! calendar's "now".

use jiff::civil::Date;
use ore_ui::{Scheme, space};
use rune::{El, row, text};

/// The height of a day's number, and the side of today's circle.
pub(crate) const DAY_NUMBER: f32 = 24.0;
/// How strongly the number of a day of the months either side steps back, where a month's weeks
/// show it: the opacity of its ink.
pub(crate) const OTHER_MONTH: f32 = 0.4;

/// `day`'s number, today's in a filled circle.
pub(crate) fn day_number(day: Date, today: bool, scheme: &Scheme) -> El {
    numbered(day.day().to_string(), today, scheme)
}

/// `day`'s number, with its month's short name on the first of a month ("1 Nov"), as a month's
/// days are numbered, so the months meeting in its first and last weeks are told apart.
pub(crate) fn month_day_number(day: Date, today: bool, scheme: &Scheme) -> El {
    let words = if day.day() == 1 { day.strftime("%-d %b").to_string() } else { day.day().to_string() };
    numbered(words, today, scheme)
}

/// `words` as a day's number: in a circle on today, stretched into a pill where they need more
/// room than a circle has.
fn numbered(words: String, today: bool, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let (font, color) = if today { (k.ty.ui_medium, k.c.white) } else { (k.ty.ui, k.c.text_base) };
    let circle = row()
        .h(DAY_NUMBER)
        .min_w(DAY_NUMBER)
        .px(space::XS)
        .center()
        .radius(DAY_NUMBER / 2.0)
        .child(text(words).font(font).color(color));
    if today { circle.fill(scheme.signal) } else { circle }
}
