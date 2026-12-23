//! The quick editor: a new event placed or drawn on the page, named where it will be, as Google
//! Calendar's and Apple Calendar's pages make one. It hangs from the event drawn on the page, and
//! holds its title, when it is and the calendar it goes on; Return or Save adds it at once, and
//! More Options carries it on beside the page, with every field. Escape, or a press anywhere on
//! the page, lets it go.

use ore_calendar::words::when;
use ore_ui::{Scheme, space};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Placement, popover};

use super::sections::Sections;
use super::{Editor, KEY, close, expand, save};
use crate::details::Hang;
use crate::look::calendar_tint;
use crate::{CalendarHost, keys};

/// The quick editor's key; its parts are keyed under it (`calendar-quick-save`).
pub(crate) const QUICK: &str = "calendar-quick";
/// How wide it is: room for a title of a few words and its time on one line.
const WIDTH: f32 = 40.0 * space::GRID;
/// The calendar's dot beside its name.
const DOT: f32 = 10.0;

/// The quick editor on `editor`'s event, hanging in `layer` from where the page drew the event: none
/// while the page draws none of it.
pub(super) fn popover<H: CalendarHost>(host: &H, editor: &Editor, scheme: &Scheme, layer: &mut Vec<El>) {
    let half = host.calendar_half();
    let Some(place) = half.shown.borrow().ghost(half.browsing().page()).cloned() else { return };
    let k = &scheme.kit;
    let sections = Sections { host, editor, scheme };
    let event = editor.draft.event();
    let words = when(&event.time, half.zone(), half.browsing().today());
    let mut lines = col()
        .w_full()
        .gap(space::XS)
        .child(sections.title().autofocus())
        .child(text(words).key(format!("{QUICK}-when")).font(k.ty.ui).color(k.c.text_muted).wrap());
    if let Some(calendar) = editor.draft.calendar(host.calendars()) {
        let dot = el().size(DOT, DOT).radius(DOT / 2.0).fill(calendar_tint(calendar, k.dark));
        lines = lines.child(
            row()
                .key(format!("{QUICK}-calendar"))
                .gap(space::SM)
                .center_y()
                .child(dot)
                .child(text(calendar.title()).font(k.ty.ui).color(k.c.text_muted).truncate()),
        );
    }
    let surface = col()
        .key(QUICK)
        .w(WIDTH)
        .role("dialog")
        .label("New Event")
        .on_escape(|host: &mut H, _: &mut Tx| close(host))
        .child(col().w_full().padding(space::MD).child(lines))
        .child(footer::<H>(editor, scheme));
    let placement = match place.hang {
        Hang::Beside => Placement::RightStart,
        Hang::Under => Placement::BottomStart,
    };
    let surface = popover::raised(k, surface.clip_rounded(k.radius.lg), k.radius.lg);
    layer.push(popover::anchored(k, surface, &place.key, placement, space::XS));
}

/// More Options, which carries the event on beside the page; and Save, which adds it.
fn footer<H: CalendarHost>(editor: &Editor, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let more = Button::new("More Options")
        .variant(ButtonVariant::Neutral)
        .on_press(|host: &mut H| expand(host))
        .build(k)
        .key(format!("{QUICK}-more"));
    let save_button = Button::new("Save")
        .variant(ButtonVariant::Submit)
        .shortcut(keys::SAVE.hint(false).unwrap_or_default())
        .disabled(!editor.can_save())
        .on_press(|host: &mut H, tx: &mut Tx| {
            save(host, tx);
        })
        .build(k)
        .key(format!("{QUICK}-save"));
    row()
        .key(format!("{KEY}-quick-footer"))
        .w_full()
        .px(space::MD)
        .py(space::SM)
        .gap(space::SM)
        .center_y()
        .border_sides([0.5, 0.0, 0.0, 0.0], k.c.border_muted)
        .child(el().grow(1.0))
        .child(more)
        .child(save_button)
}

#[cfg(test)]
mod tests;
