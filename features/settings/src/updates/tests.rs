use ore_core::document::Href;
use rune::Runtime;

use super::*;
use crate::tests::{Host, element, opened, settle, shown, window};

fn newer(version: &str) -> Newer {
    Newer { version: version.to_owned(), page: Href::parse("https://updates.example/ore/Ore.dmg").unwrap(), held: None }
}

fn held(version: &str, why: &str) -> Newer {
    Newer { held: Some(why.to_owned()), ..newer(version) }
}

/// A copy at 0.1.0 with Ore `version` downloaded and checked.
fn ready(version: &str) -> Updates {
    let mut updates = Updates::new("0.1.0");
    assert_eq!(updates.step(Event::Due), Effect::Look);
    assert_eq!(updates.step(Event::Found(Ok(Some(newer(version))))), Effect::Download(version.to_owned()));
    assert_eq!(updates.step(Event::Staged(Ok(()))), Effect::None);
    updates
}

#[test]
fn a_newer_ore_found_downloads_unasked_and_waits_to_go_in() {
    let mut updates = Updates::new("0.1.0");
    assert_eq!(updates.step(Event::Due), Effect::Look);
    assert!(updates.is_busy());
    assert_eq!(updates.step(Event::Due), Effect::None, "one look at a time");
    assert_eq!(updates.step(Event::Check), Effect::None);

    assert_eq!(updates.step(Event::Found(Ok(Some(newer("0.2.0"))))), Effect::Download("0.2.0".to_owned()));
    assert_eq!(updates.step(Event::Check), Effect::None, "nothing more to look for while it downloads");
    assert_eq!(updates.step(Event::Staged(Ok(()))), Effect::None);
    assert!(!updates.is_busy());
    assert_eq!(updates.phase, Phase::Ready("0.2.0".to_owned()));
    assert_eq!(updates.step(Event::Due), Effect::None, "one is ready already");
}

#[test]
fn a_ready_update_goes_in_on_restart_and_ore_opens_it() {
    let mut updates = ready("0.2.0");
    assert_eq!(updates.step(Event::Restart), Effect::Install { relaunch: true });
    assert_eq!(updates.step(Event::Restart), Effect::None, "once");
    assert_eq!(updates.step(Event::Installed(Ok(()))), Effect::Relaunch);
}

#[test]
fn a_ready_update_goes_in_as_ore_quits_without_opening_again() {
    let mut updates = ready("0.2.0");
    assert_eq!(updates.step(Event::Quit), Effect::Install { relaunch: false });
    assert_eq!(updates.step(Event::Installed(Ok(()))), Effect::None);

    let mut nothing = Updates::new("0.1.0");
    assert_eq!(nothing.step(Event::Quit), Effect::None, "nothing downloaded, nothing goes in");
}

#[test]
fn quitting_while_restart_puts_it_in_place_waits_for_it_and_opens_nothing() {
    let mut updates = ready("0.2.0");
    assert_eq!(updates.step(Event::Restart), Effect::Install { relaunch: true });
    assert_eq!(updates.step(Event::Quit), Effect::AwaitInstall, "not cut off halfway");
    assert_eq!(updates.step(Event::Installed(Ok(()))), Effect::None, "Ore is quitting: the next launch opens it");
    assert_eq!(updates.step(Event::Quit), Effect::None, "in place: nothing more to wait for");
}

#[test]
fn an_update_that_wont_go_in_on_restart_tells_the_person_why_and_is_looked_for_again() {
    let mut updates = ready("0.2.0");
    assert_eq!(updates.step(Event::Restart), Effect::Install { relaunch: true });
    let told = Effect::Tell("Couldn’t update Ore: the downloaded update changed.".into());
    assert_eq!(updates.step(Event::Installed(Err("the downloaded update changed".into()))), told);
    assert_eq!(updates.phase, Phase::Idle(Last::Failed("the downloaded update changed".into())));
    assert_eq!(updates.offer(), Offer::Check);
    assert_eq!(updates.step(Event::Due), Effect::Look);
}

#[test]
fn an_update_that_wont_go_in_as_ore_quits_tells_no_one() {
    let mut updates = ready("0.2.0");
    assert_eq!(updates.step(Event::Quit), Effect::Install { relaunch: false });
    assert_eq!(updates.step(Event::Installed(Err("the disk is full".into()))), Effect::None, "Ore has gone");

    let mut restarting = ready("0.2.0");
    assert_eq!(restarting.step(Event::Restart), Effect::Install { relaunch: true });
    assert_eq!(restarting.step(Event::Quit), Effect::AwaitInstall);
    assert_eq!(restarting.step(Event::Installed(Err("the disk is full".into()))), Effect::None, "quit meanwhile");
}

#[test]
fn what_the_person_can_do_follows_where_updates_stand() {
    let mut updates = Updates::new("0.1.0");
    assert_eq!(updates.offer(), Offer::Check);
    assert_eq!(updates.step(Event::Due), Effect::Look);
    assert_eq!(updates.offer(), Offer::Wait);
    assert_eq!(updates.step(Event::Found(Ok(Some(newer("0.2.0"))))), Effect::Download("0.2.0".into()));
    assert_eq!(updates.offer(), Offer::Wait);
    assert_eq!(updates.step(Event::Staged(Ok(()))), Effect::None);
    assert_eq!(updates.offer(), Offer::Restart("0.2.0"));
    assert_eq!(updates.step(Event::Restart), Effect::Install { relaunch: true });
    assert_eq!(updates.offer(), Offer::Installing("0.2.0"));
    assert_eq!(updates.step(Event::Installed(Ok(()))), Effect::Relaunch);
    assert_eq!(updates.offer(), Offer::Installing("0.2.0"), "until Ore has gone");

    let mut held_back = Updates::new("0.1.0");
    assert_eq!(held_back.step(Event::Check), Effect::Look);
    let found = held("0.2.0", "this copy of Ore can’t replace itself: move it to Applications");
    assert_eq!(held_back.step(Event::Found(Ok(Some(found.clone())))), Effect::None);
    assert_eq!(held_back.offer(), Offer::Download(&found));
}

#[test]
fn a_download_that_fails_says_why_and_the_next_look_tries_again() {
    let mut updates = Updates::new("0.1.0");
    assert_eq!(updates.step(Event::Due), Effect::Look);
    assert_eq!(updates.step(Event::Found(Ok(Some(newer("0.2.0"))))), Effect::Download("0.2.0".to_owned()));
    assert_eq!(updates.step(Event::Staged(Err("Gatekeeper turned it away".into()))), Effect::None);
    assert_eq!(updates.phase, Phase::Idle(Last::Failed("Gatekeeper turned it away".into())));
    assert_eq!(updates.step(Event::Due), Effect::Look);
}

#[test]
fn a_look_the_person_asked_for_answers_them_one_they_didnt_fails_quietly() {
    let mut updates = Updates::new("0.1.0");
    assert_eq!(updates.step(Event::Check), Effect::Look);
    assert_eq!(updates.step(Event::Found(Ok(None))), Effect::None);
    assert_eq!(updates.phase, Phase::Idle(Last::Latest));

    assert_eq!(updates.step(Event::Due), Effect::Look);
    assert_eq!(updates.step(Event::Found(Err("offline".into()))), Effect::None);
    assert_eq!(updates.phase, Phase::Idle(Last::Latest), "what showed before stays");

    assert_eq!(updates.step(Event::Check), Effect::Look);
    assert_eq!(updates.step(Event::Found(Err("offline".into()))), Effect::None);
    assert_eq!(updates.phase, Phase::Idle(Last::Failed("offline".into())));
}

#[test]
fn a_copy_that_cant_replace_itself_hears_of_the_newer_ore_downloads_nothing_and_goes_on_looking() {
    let mut updates = Updates::new("0.1.0");
    assert_eq!(updates.step(Event::Due), Effect::Look);
    let found = held("0.2.0", "this copy of Ore can’t replace itself: move it to Applications");
    assert_eq!(updates.step(Event::Found(Ok(Some(found.clone())))), Effect::None);
    assert_eq!(updates.phase, Phase::Idle(Last::Held(found.clone())));
    assert_eq!(updates.step(Event::Quit), Effect::None);

    assert_eq!(updates.step(Event::Due), Effect::Look, "it goes on looking, as the row offers no Check Now");
    assert_eq!(updates.step(Event::Found(Err("offline".into()))), Effect::None);
    assert_eq!(updates.phase, Phase::Idle(Last::Held(found)), "what showed before stays");
    assert_eq!(updates.step(Event::Due), Effect::Look);
    let newest = held("0.3.0", "this copy of Ore can’t replace itself: move it to Applications");
    assert_eq!(updates.step(Event::Found(Ok(Some(newest.clone())))), Effect::None);
    assert_eq!(updates.phase, Phase::Idle(Last::Held(newest)), "the newest held, not the one before");
    assert_eq!(updates.step(Event::Due), Effect::Look);
    let takes = Effect::Download("0.3.0".into());
    assert_eq!(updates.step(Event::Found(Ok(Some(newer("0.3.0"))))), takes, "once the feed offers one it can take");
}

#[test]
fn answers_nothing_asked_for_change_nothing() {
    let mut updates = Updates::new("0.1.0");
    let before = updates.clone();
    for event in
        [Event::Found(Ok(Some(newer("0.2.0")))), Event::Staged(Ok(())), Event::Installed(Ok(())), Event::Restart]
    {
        assert_eq!(updates.step(event), Effect::None);
        assert_eq!(updates, before);
    }
}

fn words(rt: &Runtime<Host>) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some("settings-updates-detail")).and_then(|e| e.text)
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
    rt.state.updates = Some(updates);
    rt.invalidate();
    settle(&mut rt);
    rt
}

#[test]
fn general_has_no_row_where_the_copy_doesnt_keep_itself_current() {
    let rt = opened();
    assert!(shown(&rt, "settings-appearance"));
    assert!(!shown(&rt, "settings-updates-detail"));
}

#[test]
fn the_row_names_this_ore_and_checks_now_on_request() {
    let mut rt = general(Updates::new("0.1.0"));
    assert!(element(&rt, |e| e.text.as_deref() == Some("Ore 0.1.0")).is_some());
    assert_eq!(words(&rt).as_deref(), Some("Ore checks for updates on its own and installs them when you quit."));

    press(&mut rt, "settings-updates-check");
    settle(&mut rt);
    assert_eq!(rt.state.update_effects, [Effect::Look]);
    assert_eq!(words(&rt).as_deref(), Some("Checking for updates…"));
    press(&mut rt, "settings-updates-check");
    settle(&mut rt);
    assert_eq!(rt.state.update_effects, [Effect::Look], "the button is off while it looks");

    rt.state.step_updates(Event::Found(Ok(None)));
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(words(&rt).as_deref(), Some("Ore is up to date."));
}

#[test]
fn a_ready_update_offers_restart_to_update() {
    let mut rt = general(ready("0.2.0"));
    assert_eq!(words(&rt).as_deref(), Some("Ore 0.2.0 is ready. It goes in when you quit Ore, or now."));
    assert!(!shown(&rt, "settings-updates-check"));
    press(&mut rt, "settings-updates-restart");
    settle(&mut rt);
    assert_eq!(rt.state.update_effects, [Effect::Install { relaunch: true }]);
    assert_eq!(words(&rt).as_deref(), Some("Installing Ore 0.2.0…"));
}

#[test]
fn a_held_update_says_why_and_links_to_its_download() {
    let mut updates = Updates::new("0.1.0");
    assert_eq!(updates.step(Event::Due), Effect::Look);
    let why = "this copy of Ore can’t replace itself: move it to Applications";
    assert_eq!(updates.step(Event::Found(Ok(Some(held("0.2.0", why))))), Effect::None);
    let mut rt = general(updates);
    assert_eq!(words(&rt).as_deref(), Some(format!("Ore 0.2.0 is out, but {why}.").as_str()));
    press(&mut rt, "settings-updates-download");
    settle(&mut rt);
    assert_eq!(rt.state.links, ["https://updates.example/ore/Ore.dmg"]);
}

#[test]
fn a_failure_reads_as_a_warning() {
    let mut updates = Updates::new("0.1.0");
    assert_eq!(updates.step(Event::Check), Effect::Look);
    assert_eq!(updates.step(Event::Found(Err("the release feed answered 503".into()))), Effect::None);
    let rt = general(updates);
    assert_eq!(words(&rt).as_deref(), Some("Couldn’t update Ore: the release feed answered 503."));
    assert!(shown(&rt, "settings-updates-check"), "and can be tried again");
}

/// The window, its sidebar's foot holding the button for `updates`, Settings closed.
fn foot(updates: Updates) -> Runtime<Host> {
    let mut rt = window();
    rt.state.updates = Some(updates);
    rt.invalidate();
    settle(&mut rt);
    rt
}

/// The sidebar's button: what it is called, and what its tooltip says.
fn sidebar_button(rt: &Runtime<Host>) -> Option<(String, String)> {
    let button = element(rt, |e| e.key.as_deref() == Some("update-button"))?;
    Some((button.label.unwrap_or_default(), button.help.unwrap_or_default()))
}

#[test]
fn the_sidebar_shows_nothing_while_ore_looks_and_downloads_unseen() {
    let mut updates = Updates::new("0.1.0");
    let mut rt = foot(updates.clone());
    assert_eq!(sidebar_button(&rt), None, "nothing known yet");

    assert_eq!(updates.step(Event::Due), Effect::Look);
    rt.state.updates = Some(updates.clone());
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(sidebar_button(&rt), None, "looking");

    assert_eq!(updates.step(Event::Found(Ok(Some(newer("0.2.0"))))), Effect::Download("0.2.0".into()));
    rt.state.updates = Some(updates);
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(sidebar_button(&rt), None, "downloading");
}

#[test]
fn a_ready_update_restarts_from_the_sidebar_which_waits_while_it_goes_in() {
    let mut rt = foot(ready("0.2.0"));
    let words = "Ore 0.2.0 is ready. It goes in when you quit Ore, or now.";
    assert_eq!(sidebar_button(&rt), Some(("Restart to Update".to_owned(), words.to_owned())));

    rt.click("update-button");
    settle(&mut rt);
    assert_eq!(rt.state.update_effects, [Effect::Install { relaunch: true }]);
    assert_eq!(sidebar_button(&rt), Some(("Installing Update…".to_owned(), "Installing Ore 0.2.0…".to_owned())));
    rt.click("update-button");
    settle(&mut rt);
    assert_eq!(rt.state.update_effects, [Effect::Install { relaunch: true }], "off while it goes in");
}

#[test]
fn a_held_update_links_to_its_download_from_the_sidebar() {
    let mut updates = Updates::new("0.1.0");
    assert_eq!(updates.step(Event::Due), Effect::Look);
    let why = "this copy of Ore can’t replace itself: move it to Applications";
    assert_eq!(updates.step(Event::Found(Ok(Some(held("0.2.0", why))))), Effect::None);
    let mut rt = foot(updates);
    assert_eq!(sidebar_button(&rt), Some(("Download Update".to_owned(), format!("Ore 0.2.0 is out, but {why}."))));

    rt.click("update-button");
    settle(&mut rt);
    assert_eq!(rt.state.links, ["https://updates.example/ore/Ore.dmg"]);
}

#[test]
fn a_copy_that_doesnt_keep_itself_current_has_no_sidebar_button() {
    let rt = window();
    assert!(shown(&rt, "settings-button"));
    assert_eq!(sidebar_button(&rt), None);
}
