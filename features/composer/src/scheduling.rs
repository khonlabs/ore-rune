//! Sending later: beside Send, a menu of times to send the message at instead, tomorrow morning,
//! tomorrow afternoon or Monday morning, each saying when that is, and Pick Date & Time…, which asks
//! for any time to come. The composer closes as Send closes it, and the host keeps the message
//! until then ([`ComposerHost::schedule`]). One taken back to be changed goes then no more, which a line
//! over the composer's buttons says, offering that time again while it is still to come ([`taken_back`]).

use ore_core::later::SendLater;
use ore_core::{TimeZone, Timestamp};
use ore_ui::{format, icons, space, widgets};
use rune::{El, col, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, DateTimeField, DateTimeFieldState, DateTimeValue, DateValue, Dialog,
    IconButton, IconButtonVariant, Kit, Menu, MenuItem, State, TimeValue,
};

use crate::ComposerHost;
use crate::asking::{Asking, InMenu, ask, has_open, stop_asking, toggle};
use crate::dock::ComposerId;
use crate::leaving::schedule;
use crate::writing::Writing;

/// What a scheduled message waits for, beside its time: Ore sends it, not the account's server.
const NEEDS_ORE: &str = "Ore sends it if it’s open then, or as soon as it opens after.";

/// How wide the menu's note is, in points: no wider than the times over it need.
const NOTE_WIDTH: f32 = 28.0 * space::GRID;

/// Whether composer `id`'s message can't be scheduled yet, as it can't be sent.
fn is_off<H: ComposerHost>(host: &H, id: ComposerId) -> bool {
    host.dock().ready(id).is_err_and(|why| !why.is_waited_for())
}

/// That composer `id`'s message goes no more at the time it was scheduled for, the person having taken it
/// back to change it, and Schedule Again, which has it go then after all. None once that time has passed.
pub(crate) fn taken_back<H: ComposerHost>(host: &H, id: ComposerId, writing: &Writing, k: &Kit) -> Option<El> {
    let now = format::now();
    let at = writing.was_for.filter(|&at| at > now)?;
    let mut again = Button::new("Schedule Again")
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Small)
        .on_press(move |host: &mut H| schedule(host, id, at));
    if is_off(host, id) {
        again = again.state(State::Disabled);
    }
    let says = format!("No longer scheduled for {}.", format::coming(at, now));
    let line = row()
        .key(id.key("taken-back"))
        .w_full()
        .px(space::MD)
        .pt(space::SM)
        .gap(space::SM)
        .center_y()
        .child(icon(&icons::CLOCK, 16.0).color(k.c.icon_muted))
        .child(text(says).font(k.ty.small).color(k.c.text_muted).wrap().grow(1.0).min_w(0.0))
        .child(again.build(k).key(id.key("schedule-again")));
    Some(line)
}

/// The button beside Send and the menu of times it opens, laid in `layer`: off while Send is.
pub(crate) fn button<H: ComposerHost>(host: &H, id: ComposerId, k: &Kit, layer: &mut Vec<El>) -> El {
    let open = has_open(host, id, InMenu::Schedule);
    let mut trigger = IconButton::new(&icons::CLOCK)
        .variant(IconButtonVariant::GhostMuted)
        .label("Schedule Send")
        .expanded(open)
        .on_press(move |host: &mut H| toggle(host, id, InMenu::Schedule));
    if is_off(host, id) {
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
    let note = text(NEEDS_ORE).font(k.ty.small).color(k.c.text_muted).wrap();
    let note = col().key(id.key("schedule-note")).w(NOTE_WIDTH).px(space::SM + space::XS).py(space::SM).child(note);
    offered.fold(menu, Menu::item).separator().item(pick).separator().custom(note).build(k, layer)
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
    let body = col()
        .w_full()
        .gap(space::SM)
        .child(field)
        .child(text(said).key(id.key("schedule-said")).font(k.ty.small).color(k.c.text_muted).wrap())
        .child(text(NEEDS_ORE).font(k.ty.small).color(k.c.text_muted).wrap());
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
