//! Sending later: beside Send, a menu of times to send the message at instead, tomorrow morning,
//! tomorrow afternoon or Monday morning, each saying when that is, and Pick Date & Time…, which asks
//! for any time to come. The composer closes as Send closes it, and the host keeps the message
//! until then ([`ComposerHost::schedule`]).

use ore_core::later::SendLater;
use ore_core::{TimeZone, Timestamp};
use ore_ui::{format, icons, space, widgets};
use rune::{El, col, row, text};
use rune_kit::{
    Button, ButtonVariant, DateTimeField, DateTimeFieldState, DateTimeValue, DateValue, Dialog, IconButton,
    IconButtonVariant, Kit, Menu, MenuItem, State, TimeValue,
};

use crate::ComposerHost;
use crate::asking::{Asking, ask, stop_asking};
use crate::dock::ComposerId;
use crate::leaving::schedule;
use crate::writing::Writing;

/// The button beside Send and the menu of times it opens, laid in `layer`: off while Send is.
pub(crate) fn button<H: ComposerHost>(host: &H, id: ComposerId, writing: &Writing, k: &Kit, layer: &mut Vec<El>) -> El {
    let open = matches!(host.dock().composer(id).and_then(|c| c.asking.as_ref()), Some(Asking::Schedule));
    let mut trigger = IconButton::new(&icons::CLOCK)
        .variant(IconButtonVariant::GhostMuted)
        .label("Schedule Send")
        .expanded(open)
        .on_press(move |host: &mut H| if open { stop_asking(host, id) } else { ask(host, id, Asking::Schedule) });
    if !writing.can_send() {
        trigger = trigger.state(State::Disabled);
    }
    let now = format::now();
    let zone = format::zone();
    let offered = SendLater::offered(now, &zone).into_iter().map(|(later, at)| {
        MenuItem::new(later.title())
            .key(id.key(&format!("schedule-{}", key(later))))
            .description(format::coming(at, now))
            .on_select(move |host: &mut H| schedule(host, id, at))
    });
    let pick = MenuItem::new("Pick Date & Time…")
        .key(id.key("schedule-pick"))
        .icon(&icons::CALENDAR)
        .on_select(move |host: &mut H| pick_time(host, id));
    let menu = Menu::new(id.key("schedule-menu"))
        .label("Schedule Send")
        .group_label("Schedule send")
        .trigger(trigger.build(k).key(id.key("schedule")))
        .open(open)
        .on_close(move |host: &mut H| stop_asking(host, id));
    offered.fold(menu, Menu::item).separator().item(pick).build(k, layer)
}

/// Pick Date & Time…: asks for when to send it, starting from the first time the menu offers.
fn pick_time<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let zone = format::zone();
    let first = SendLater::TomorrowMorning.at(format::now(), &zone);
    ask(host, id, Asking::PickTime(DateTimeFieldState::new(value(first, &zone))));
}

/// The dialog that asks when to send composer `id`'s message, the time to come in `when`.
pub(crate) fn dialog<H: ComposerHost>(id: ComposerId, when: &DateTimeFieldState, k: &Kit, layer: &mut Vec<El>) {
    let now = format::now();
    let zone = format::zone();
    let at = when.value().and_then(|value| moment(value, &zone));
    let field = DateTimeField::new(when)
        .key(id.key("schedule-when"))
        .label("Date and time")
        .allow_empty(false)
        .width(None)
        .on_edit(move |host: &mut H| host.dock_mut().when_mut(id))
        .build_with_picker(k, layer);
    let said = match at {
        Some(at) if at > now => format!("It will be sent {}.", format::coming(at, now)),
        Some(_) => "Choose a time that hasn’t passed.".to_owned(),
        None => "Choose a date and a time.".to_owned(),
    };
    let note = "Ore sends it if it’s open then, or as soon as it opens after.";
    let body = col()
        .w_full()
        .gap(space::SM)
        .child(field)
        .child(text(said).key(id.key("schedule-said")).font(k.ty.small).color(k.c.text_muted).wrap())
        .child(text(note).font(k.ty.small).color(k.c.text_muted).wrap());
    let mut go = Button::new("Schedule Send").variant(ButtonVariant::Submit);
    match at.filter(|&at| at > now) {
        Some(at) => go = go.on_press(move |host: &mut H| schedule(host, id, at)),
        None => go = go.state(State::Disabled),
    }
    let footer = row()
        .gap(space::SM)
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Neutral)
                .on_press(move |host: &mut H| stop_asking(host, id))
                .build(k)
                .key(id.key("schedule-cancel")),
        )
        .child(go.build(k).key(id.key("schedule-confirm")).default_button());
    Dialog::new(id.key("schedule-time"), "Schedule Send")
        .child(widgets::dialog_body(k, body))
        .footer(footer)
        .fit()
        .open(true)
        .on_close(move |host: &mut H| stop_asking(host, id))
        .build(k, layer);
}

/// What a test or a key names `later` by.
fn key(later: SendLater) -> &'static str {
    match later {
        SendLater::TomorrowMorning => "tomorrow-morning",
        SendLater::TomorrowAfternoon => "tomorrow-afternoon",
        SendLater::MondayMorning => "monday-morning",
    }
}

/// `at` as the field shows it, to the minute, in `zone`.
fn value(at: Timestamp, zone: &TimeZone) -> Option<DateTimeValue> {
    let local = at.to_zoned(zone.clone());
    let date = DateValue::new(i32::from(local.year()), local.month().unsigned_abs(), local.day().unsigned_abs())?;
    let time = TimeValue::hm(local.hour().unsigned_abs(), local.minute().unsigned_abs())?;
    Some(DateTimeValue::new(date, time))
}

/// The moment the field's `value` names in `zone`: on a day the clocks skip that time, the moment
/// after the gap.
fn moment(value: DateTimeValue, zone: &TimeZone) -> Option<Timestamp> {
    let (date, time) = (value.date(), value.time());
    let year = i16::try_from(date.year()).ok()?;
    let small = |n: u8| i8::try_from(n).ok();
    let day = jiff::civil::Date::new(year, small(date.month())?, small(date.day())?).ok()?;
    let local = day.at(small(time.hour())?, small(time.minute())?, 0, 0);
    local.to_zoned(zone.clone()).ok().map(|zoned| zoned.timestamp())
}

#[cfg(test)]
mod tests;
