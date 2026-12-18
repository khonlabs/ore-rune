use rune::Runtime;

use super::*;
use crate::tests::{Host, element, opened, settle, shown, window};

fn at(phase: Phase) -> Updates {
    Updates::new("0.1.0", phase)
}

fn downloading(done: Option<f32>) -> Updates {
    at(Phase::Downloading { version: "0.2.0".to_owned(), done })
}

#[test]
fn what_the_person_can_do_follows_where_updates_stand() {
    assert_eq!(at(Phase::Idle(Last::Unknown)).offer(), Offer::Check);
    assert_eq!(at(Phase::Idle(Last::Failed("offline".into()))).offer(), Offer::Check, "and try again");
    assert_eq!(at(Phase::Checking).offer(), Offer::Wait);
    assert_eq!(downloading(Some(0.5)).offer(), Offer::Wait);
    assert_eq!(at(Phase::Ready("0.2.0".into())).offer(), Offer::Restart("0.2.0"));
    assert_eq!(at(Phase::Installed("0.2.0".into())).offer(), Offer::Restart("0.2.0"), "already in place");
    assert_eq!(at(Phase::Installing("0.2.0".into())).offer(), Offer::Installing("0.2.0"));
    assert_eq!(at(Phase::Download("0.2.0".into())).offer(), Offer::Download("0.2.0"));
}

fn words(rt: &Runtime<Host>) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some("settings-updates-words")).and_then(|e| e.text)
}

/// Presses the button keyed `key`, scrolled to first, as the person would: the row is at the foot
/// of General.
fn press(rt: &mut Runtime<Host>, key: &str) {
    let page = element(rt, |e| e.key.as_deref().is_some_and(|k| k.starts_with("settings-page-")));
    let [px, top, pw, ph] = page.expect("a page shows").rect;
    for _ in 0..24 {
        let button = element(rt, |e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} shows"));
        let [_, y, _, h] = button.rect;
        if y >= top && y + h <= top + ph {
            break;
        }
        rt.wheel(px + pw / 2.0, top + ph / 2.0, if y < top { 60.0 } else { -60.0 });
        settle(rt);
    }
    rt.click(key);
}

/// General, open, with the row showing `updates`.
fn general(updates: Updates) -> Runtime<Host> {
    let mut rt = opened();
    show(&mut rt, updates);
    rt
}

/// The host's updater says where updates stand now.
fn show(rt: &mut Runtime<Host>, updates: Updates) {
    rt.state.updates = Some(updates);
    rt.invalidate();
    settle(rt);
}

#[test]
fn general_has_no_row_where_the_copy_doesnt_keep_itself_current() {
    let rt = opened();
    assert!(shown(&rt, "settings-appearance"));
    assert!(!shown(&rt, "settings-updates-detail"));
}

#[test]
fn the_row_names_this_ore_and_checks_now_on_request() {
    let mut rt = general(at(Phase::Idle(Last::Unknown)));
    assert!(element(&rt, |e| e.text.as_deref() == Some("Ore 0.1.0")).is_some());
    assert_eq!(words(&rt).as_deref(), Some("Ore checks for updates on its own and installs them when you quit."));

    press(&mut rt, "settings-updates-check");
    settle(&mut rt);
    assert_eq!(rt.state.checks, 1);

    show(&mut rt, at(Phase::Checking));
    assert_eq!(words(&rt).as_deref(), Some("Checking for updates…"));
    press(&mut rt, "settings-updates-check");
    settle(&mut rt);
    assert_eq!(rt.state.checks, 1, "the button is off while it looks");

    show(&mut rt, at(Phase::Idle(Last::Latest)));
    assert_eq!(words(&rt).as_deref(), Some("Ore is up to date."));
}

#[test]
fn a_download_shows_how_far_it_has_come() {
    let mut rt = general(downloading(None));
    assert_eq!(words(&rt).as_deref(), Some("Downloading Ore 0.2.0…"));
    assert!(shown(&rt, "settings-updates-progress"), "a bar that sweeps until the size is known");

    show(&mut rt, downloading(Some(0.42)));
    assert_eq!(words(&rt).as_deref(), Some("Downloading Ore 0.2.0… 42%"));

    show(&mut rt, at(Phase::Ready("0.2.0".into())));
    assert!(!shown(&rt, "settings-updates-progress"), "the bar goes once it is downloaded");
}

#[test]
fn a_ready_update_offers_restart_to_update() {
    let mut rt = general(at(Phase::Ready("0.2.0".into())));
    assert_eq!(words(&rt).as_deref(), Some("Ore 0.2.0 is ready. It goes in when you quit Ore, or now."));
    assert!(!shown(&rt, "settings-updates-check"));
    press(&mut rt, "settings-updates-restart");
    settle(&mut rt);
    assert_eq!(rt.state.installs, 1);
}

#[test]
fn an_update_this_copy_cant_take_offers_its_download() {
    let mut rt = general(at(Phase::Download("0.2.0".into())));
    assert_eq!(words(&rt).as_deref(), Some("Ore 0.2.0 is out. This copy can’t replace itself: download it instead."));
    press(&mut rt, "settings-updates-download");
    settle(&mut rt);
    assert_eq!(rt.state.installs, 1);
}

#[test]
fn a_failure_reads_as_a_warning() {
    let rt = general(at(Phase::Idle(Last::Failed("the release feed answered 503".into()))));
    assert_eq!(words(&rt).as_deref(), Some("Couldn’t update Ore: the release feed answered 503"));
    assert!(shown(&rt, "settings-updates-check"), "and can be tried again");
}

/// The window, its sidebar's foot holding the button for `updates`, Settings closed.
fn foot(updates: Updates) -> Runtime<Host> {
    let mut rt = window();
    show(&mut rt, updates);
    rt
}

/// The sidebar's button: what it is called, and what its tooltip says.
fn sidebar_button(rt: &Runtime<Host>) -> Option<(String, String)> {
    let button = element(rt, |e| e.key.as_deref() == Some("update-button"))?;
    Some((button.label.unwrap_or_default(), button.help.unwrap_or_default()))
}

#[test]
fn the_sidebar_shows_nothing_while_ore_looks_and_downloads_unseen() {
    let mut rt = foot(at(Phase::Idle(Last::Unknown)));
    assert_eq!(sidebar_button(&rt), None, "nothing known yet");
    show(&mut rt, at(Phase::Checking));
    assert_eq!(sidebar_button(&rt), None, "looking");
    show(&mut rt, downloading(Some(0.3)));
    assert_eq!(sidebar_button(&rt), None, "downloading");
}

#[test]
fn a_ready_update_restarts_from_the_sidebar_which_waits_while_it_goes_in() {
    let mut rt = foot(at(Phase::Ready("0.2.0".into())));
    let words = "Ore 0.2.0 is ready. It goes in when you quit Ore, or now.";
    assert_eq!(sidebar_button(&rt), Some(("Restart to Update".to_owned(), words.to_owned())));
    rt.click("update-button");
    settle(&mut rt);
    assert_eq!(rt.state.installs, 1);

    show(&mut rt, at(Phase::Installing("0.2.0".into())));
    assert_eq!(sidebar_button(&rt), Some(("Installing Update…".to_owned(), "Installing Ore 0.2.0…".to_owned())));
    rt.click("update-button");
    settle(&mut rt);
    assert_eq!(rt.state.installs, 1, "off while it goes in");
}

#[test]
fn an_update_this_copy_cant_take_offers_its_download_from_the_sidebar() {
    let mut rt = foot(at(Phase::Download("0.2.0".into())));
    let words = "Ore 0.2.0 is out. This copy can’t replace itself: download it instead.";
    assert_eq!(sidebar_button(&rt), Some(("Download Update".to_owned(), words.to_owned())));
    rt.click("update-button");
    settle(&mut rt);
    assert_eq!(rt.state.installs, 1);
}

#[test]
fn a_copy_that_doesnt_keep_itself_current_has_no_sidebar_button() {
    let rt = window();
    assert!(shown(&rt, "settings-button"));
    assert_eq!(sidebar_button(&rt), None);
}
