//! Quick Event: a new event in one sentence, as Apple Calendar's + makes one and Google Calendar's
//! quick add did. The + in the toolbar, ⌥⌘N and the File menu open a field under the +; what is
//! typed there reads as it is typed ("Lunch with Mai tomorrow at noon", "ประชุมทีม พรุ่งนี้ บ่าย 2"),
//! the title, the time and the repeats it makes showing under it ([`Sentence`]). Return adds the
//! event on the calendar new events go on and shows it, its details open, where the page has it,
//! else on its day. Escape, or a press anywhere else, lets it go.

use jiff::civil::Date;
use ore_calendar::describe::describe;
use ore_calendar::event::EventId;
use ore_calendar::layout::{days_of, grid_minutes};
use ore_calendar::sentence::Sentence;
use ore_calendar::words::when;
use ore_ui::{Scheme, space};
use rune::{El, TextEdit, Tx, col, text};
use rune_kit::{Placement, Popover, TextInput};

use crate::header::{move_page, reveal};
use crate::look::UNTITLED;
use crate::{CalendarHost, Kind, asking, time_grid};

/// The popover's key; the + it hangs from is its trigger.
pub(crate) const KEY: &str = "calendar-quick-event";
/// The field's key.
pub(crate) const FIELD: &str = "calendar-quick-event-field";
/// How wide it is: room for a sentence of a few words, and the time it makes, on a line each.
const WIDTH: f32 = 45.0 * space::GRID;
/// What the empty field suggests.
const PLACEHOLDER: &str = "Lunch with Mai tomorrow at noon";

/// Whether the field shows, and what it holds.
#[derive(Debug, Default)]
pub(crate) struct QuickEvent {
    open: bool,
    field: TextEdit,
}

impl QuickEvent {
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Closes it, emptied.
    pub(crate) fn close(&mut self) {
        *self = Self::default();
    }
}

/// Opens the field, empty, taking the keyboard. False when it is open already, or there is no
/// calendar to add an event to.
pub(crate) fn open<H: CalendarHost>(host: &mut H) -> bool {
    let closed = !host.calendar_half().quick_event.open;
    let opens = closed && host.calendars().default_calendar().is_some();
    if opens {
        let mut field = TextEdit::default();
        field.focused = true;
        host.calendar_half_mut().quick_event = QuickEvent { open: true, field };
    }
    opens
}

/// Opens the field holding `words`, as if typed there. False when there is no calendar to add an
/// event to.
pub(crate) fn type_in<H: CalendarHost>(host: &mut H, words: &str) -> bool {
    open(host);
    let quick = &mut host.calendar_half_mut().quick_event;
    quick.field.replace_text(words);
    quick.open
}

/// `trigger`, the toolbar's +, with the field hanging under it while it is open, in `layer`.
pub(crate) fn popover<H: CalendarHost>(host: &H, trigger: El, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let quick = &host.calendar_half().quick_event;
    let mut popover = Popover::new(KEY)
        .trigger(trigger)
        .label("Quick Event")
        .width(WIDTH)
        .padding(space::SM)
        .open(quick.open)
        .placement(Placement::BottomStart)
        .on_close(|host: &mut H| host.calendar_half_mut().quick_event.close());
    if quick.open {
        popover = popover.child(content(host, &quick.field, scheme));
    }
    popover.build(&scheme.kit, layer)
}

/// The field, and under it the title and the time what it holds makes.
fn content<H: CalendarHost>(host: &H, field: &TextEdit, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let input = TextInput::new(field)
        .label("Quick Event")
        .placeholder(PLACEHOLDER)
        .spellcheck(false)
        .width(None)
        .on_edit(|host: &mut H| &mut host.calendar_half_mut().quick_event.field)
        .on_submit(|host: &mut H, tx: &mut Tx| {
            add(host, tx);
        })
        .build(k)
        .key(FIELD)
        .autofocus();
    let (title, time) = reading(host, &field.text);
    col().key(format!("{KEY}-content")).w_full().gap(space::XS).child(input).child(
        col()
            .px(space::XS)
            .child(text(title).key(format!("{KEY}-title")).font(k.ty.ui_medium).color(k.c.text_base).truncate())
            .child(text(time).key(format!("{KEY}-when")).font(k.ty.ui).color(k.c.text_muted).wrap()),
    )
}

/// What `typed` makes, in words: its title ("New Event" while nothing is typed), and when it
/// happens, with how it repeats when it does.
fn reading<H: CalendarHost>(host: &H, typed: &str) -> (String, String) {
    let half = host.calendar_half();
    let (now, zone) = (half.now(), half.zone());
    let sentence = Sentence::read(typed, now, zone);
    let words = sentence.time(host.calendars(), now, zone).map_or_else(String::new, |time| {
        let words = when(&time, zone, half.browsing().today());
        match &sentence.repeats {
            Some(rule) => format!("{words} · {}", describe(rule, days_of(&time, zone).0, zone)),
            None => words,
        }
    });
    let title = match sentence.title {
        _ if typed.trim().is_empty() => "New Event".to_owned(),
        title if title.is_empty() => UNTITLED.to_owned(),
        title => title,
    };
    (title, words)
}

/// Adds the event the field's words make, closes the field and shows the event. False when the
/// field holds nothing, or there is no calendar to add an event to.
pub(crate) fn add<H: CalendarHost>(host: &mut H, tx: &mut Tx) -> bool {
    let half = host.calendar_half();
    let typed = half.quick_event.field.text.trim();
    if typed.is_empty() {
        return false;
    }
    let (now, zone) = (half.now(), half.zone().clone());
    let sentence = Sentence::read(typed, now, &zone);
    let Some(draft) = sentence.draft(host.calendars(), now, &zone, &mut || host.random()) else { return false };
    let id = asking::first_occurrence(draft.event());
    let (day, _) = days_of(&draft.event().time, &zone);
    host.calendar_half_mut().quick_event.close();
    if let Some(minutes) = grid_minutes(&draft.event().time, day, &zone) {
        time_grid::show_minutes(host, minutes, tx);
    }
    asking::act(host, asking::Event::saving(draft));
    show(host, id, day);
    true
}

/// Shows event `id`, its details open: where it is, on a page that draws a day's events; else on
/// `day`, its first.
fn show<H: CalendarHost>(host: &mut H, id: EventId, day: Date) {
    let browsing = host.calendar_half().browsing();
    if browsing.kind() != Kind::Year && browsing.page().contains(day) {
        move_page(host, |browsing| browsing.open(id));
    } else {
        reveal(host, id, day);
    }
}

#[cfg(test)]
mod tests;
