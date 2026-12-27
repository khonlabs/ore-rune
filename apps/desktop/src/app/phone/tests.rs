//! Phone links handed to the app that makes calls, a dialer in memory standing in for the system's.

use std::sync::Arc;

use ore_core::document::Href;
use rune::Runtime;

use super::*;
use crate::testing::{demo, settle, told, window};

/// The demo in a window, placing its calls through `dialer`.
fn calling_through(dialer: &MemoryDialer) -> (Runtime<App>, std::sync::mpsc::Receiver<()>) {
    let (mut rt, woken) = window(demo().dialling_with(Arc::new(dialer.clone())));
    settle(&mut rt, &woken);
    (rt, woken)
}

fn number() -> Href {
    Href::parse("tel:+66 2 123 4567").unwrap()
}

#[test]
fn a_phone_link_goes_to_the_app_that_makes_calls() {
    let dialer = MemoryDialer::default();
    let (mut rt, woken) = calling_through(&dialer);
    rt.update(|app, tx| app.open_link(&number(), tx));
    settle(&mut rt, &woken);
    assert_eq!(dialer.dialled(), [number()]);
    assert!(rt.take_url_requests().is_empty(), "the dialer has it, not Rune");
    assert!(told(&rt).is_empty());
}

#[test]
fn a_meetings_number_is_dialled_with_what_it_keys_in() {
    let dialer = MemoryDialer::default();
    let (mut rt, woken) = calling_through(&dialer);
    let joining = Href::parse("tel:+16699006833,,84512345678#").unwrap();
    rt.update(|app, tx| app.open_link(&joining, tx));
    settle(&mut rt, &woken);
    assert_eq!(dialer.dialled(), [joining]);
    assert!(told(&rt).is_empty());
}

#[test]
fn a_call_no_app_takes_is_told_of() {
    let (mut rt, woken) = calling_through(&MemoryDialer::refusing());
    rt.update(|app, tx| app.open_link(&number(), tx));
    settle(&mut rt, &woken);
    let told: Vec<String> = told(&rt).into_iter().map(|(_, text)| text).collect();
    assert_eq!(told, ["Couldn’t call +6621234567: no app on this computer makes calls."]);
}

#[test]
fn web_and_mail_links_still_go_through_rune() {
    let dialer = MemoryDialer::default();
    let (mut rt, woken) = calling_through(&dialer);
    rt.update(|app, tx| app.open_link(&Href::parse("https://ore.example/").unwrap(), tx));
    settle(&mut rt, &woken);
    assert_eq!(rt.take_url_requests(), ["https://ore.example/"]);
    assert!(dialer.dialled().is_empty());
}
