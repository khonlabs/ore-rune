use ore_core::later::SendLater;
use ore_ui::format;
use rune_kit::{DateTimeValue, DateValue, TimeValue};

use super::{moment, value};
use rune::Key;

use crate::tests::{Host, click, command, texts, type_text, writing_new};

/// A new message to Ploy, ready to go.
fn addressed() -> rune::Runtime<Host> {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    command(&mut rt, Key::Command('4'), false, true);
    type_text(&mut rt, "Lunch");
    rt
}

/// When the menu's first time is, from now.
fn tomorrow_morning() -> ore_core::Timestamp {
    SendLater::TomorrowMorning.at(format::now(), &format::zone())
}

#[test]
fn the_menu_beside_send_sends_the_message_at_a_time_it_offers() {
    let mut rt = addressed();
    click(&mut rt, "composer-1-schedule");
    assert!(rt.find("composer-1-schedule-tomorrow-afternoon").is_some());
    let said = format::coming(tomorrow_morning(), format::now());
    assert!(texts(&rt).contains(&said), "each time says when it is: {said}");

    click(&mut rt, "composer-1-schedule-tomorrow-morning");
    assert!(rt.state.dock.is_empty(), "the composer closes as Send closes it");
    assert!(rt.state.sent.is_empty(), "not sent now");
    let [(draft, at)] = &rt.state.scheduled[..] else { panic!("one scheduled") };
    assert_eq!((draft.to.as_str(), *at), ("ploy@ore.example", tomorrow_morning()));
    assert_eq!(rt.state.saves, 1, "kept in Drafts just before, as Send keeps it");
}

#[test]
fn a_message_with_no_one_to_send_to_isnt_scheduled() {
    let mut rt = writing_new();
    click(&mut rt, "composer-1-schedule");
    assert!(rt.find("composer-1-schedule-tomorrow-morning").is_none(), "off while Send is");
    assert!(rt.state.scheduled.is_empty());
}

#[test]
fn a_time_picked_is_sent_at_once_it_is_one_to_come() {
    let mut rt = addressed();
    click(&mut rt, "composer-1-schedule");
    click(&mut rt, "composer-1-schedule-pick");
    assert!(rt.find("composer-1-schedule-time-dialog").is_some());

    let id = rt.state.dock.composers()[0].id;
    let past = value(format::now() - jiff::SignedDuration::from_hours(48), &format::zone());
    rt.update(|host, _| host.dock.when_mut(id).set_value(past));
    crate::tests::settle(&mut rt);
    assert!(texts(&rt).iter().any(|said| said == "Choose a time that hasn’t passed."));
    click(&mut rt, "composer-1-schedule-confirm");
    assert!(rt.state.scheduled.is_empty(), "not to a time gone by");

    let coming = value(tomorrow_morning(), &format::zone());
    rt.update(|host, _| host.dock.when_mut(id).set_value(coming));
    crate::tests::settle(&mut rt);
    click(&mut rt, "composer-1-schedule-confirm");
    assert_eq!(rt.state.scheduled.iter().map(|(_, at)| *at).collect::<Vec<_>>(), [tomorrow_morning()]);
    assert!(rt.state.dock.is_empty());
}

#[test]
fn cancel_leaves_the_message_to_be_written_on() {
    let mut rt = addressed();
    click(&mut rt, "composer-1-schedule");
    click(&mut rt, "composer-1-schedule-pick");
    click(&mut rt, "composer-1-schedule-cancel");
    assert!(rt.find("composer-1-schedule-time-dialog").is_none());
    assert!(rt.state.scheduled.is_empty() && rt.state.dock.composers().len() == 1);
}

#[test]
fn the_field_reads_a_moment_where_the_person_is() {
    let zone = ore_core::TimeZone::get("Asia/Bangkok").unwrap();
    let picked = DateTimeValue::new(DateValue::new(2026, 12, 14).unwrap(), TimeValue::hm(8, 30).unwrap());
    let at = moment(picked, &zone).unwrap();
    assert_eq!(at, "2026-12-14T01:30:00Z".parse().unwrap());
    assert_eq!(value(at, &zone), Some(picked));
}

#[test]
fn a_message_with_nothing_in_it_is_scheduled_once_the_person_says_so() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    click(&mut rt, "composer-1-schedule");
    click(&mut rt, "composer-1-schedule-tomorrow-morning");
    assert!(rt.state.scheduled.is_empty(), "asked first");
    assert!(texts(&rt).iter().any(|said| said == "Schedule Anyway"));
    click(&mut rt, "composer-1-send-anyway-confirm");
    assert_eq!(rt.state.scheduled.iter().map(|(_, at)| *at).collect::<Vec<_>>(), [tomorrow_morning()]);
}

#[test]
fn a_scheduled_message_taken_back_is_scheduled_for_its_time_again_in_one_press() {
    let mut rt = addressed();
    click(&mut rt, "composer-1-schedule");
    click(&mut rt, "composer-1-schedule-tomorrow-morning");
    let (draft, at) = rt.state.scheduled.pop().expect("scheduled");
    rt.update(|host, _| crate::go_on(host, draft, Some(at)));
    crate::tests::settle(&mut rt);
    let said = format!("No longer scheduled for {}.", format::coming(at, format::now()));
    assert!(texts(&rt).contains(&said), "{said}");

    type_text(&mut rt, " on Friday");
    click(&mut rt, "composer-1-schedule-again");
    let [(draft, then)] = &rt.state.scheduled[..] else { panic!("scheduled again") };
    assert_eq!((draft.subject.as_str(), *then), ("Lunch on Friday", at));
}

#[test]
fn a_time_gone_by_isnt_offered_again() {
    let mut rt = addressed();
    let id = rt.state.dock.composers()[0].id;
    rt.update(|host, _| crate::leaving::send(host, id));
    let draft = rt.state.sent.pop().expect("sent");
    rt.update(|host, _| crate::go_on(host, draft, Some(format::now() - jiff::SignedDuration::from_hours(1))));
    crate::tests::settle(&mut rt);
    assert!(rt.find("composer-1-taken-back").is_none());
}
