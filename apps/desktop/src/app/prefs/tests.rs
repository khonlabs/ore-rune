use std::fs;

use ore_core::fixture;

use super::*;

fn wake() -> Wake {
    Wake::default()
}

#[test]
fn with_nothing_kept_the_sidebar_starts_as_standard() {
    let (mut preferences, kept) = Preferences::start(Prefs::memory(), wake());
    assert_eq!(kept.arrangement.order(), ["all-inboxes", "flagged", "all-sent", "all-mail"]);
    assert_eq!(kept.arrangement.closed().count(), 0);
    assert_eq!(preferences.failure(), None);
}

#[test]
fn what_the_person_changed_is_there_the_next_time_ore_starts() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let (mut preferences, _) = Preferences::start(Prefs::at(&path), wake());
    let order = vec!["all-mail", "all-inboxes", "flagged", "all-sent"];
    preferences.keep(Preference::Sidebar(order.clone(), vec![fixture::WORK]));
    preferences.close();
    assert_eq!(preferences.failure(), None);

    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.arrangement.order(), order);
    assert!(kept.arrangement.is_closed(fixture::WORK) && !kept.arrangement.is_closed(fixture::PERSONAL));
}

#[test]
fn the_last_change_made_is_the_one_kept() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let (mut preferences, _) = Preferences::start(Prefs::at(&path), wake());
    preferences.keep(Preference::Sidebar(vec!["flagged"], vec![fixture::WORK]));
    preferences.keep(Preference::Sidebar(vec!["all-sent"], Vec::new()));
    preferences.close();

    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.arrangement.order(), ["all-sent", "all-inboxes", "flagged", "all-mail"]);
    assert_eq!(kept.arrangement.closed().count(), 0);
}

#[test]
fn a_preference_kept_in_a_shape_ore_cant_read_starts_at_its_default() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    fs::write(&path, r#"{"sidebar.order": 7, "sidebar.closed-accounts": [2, "three"]}"#).unwrap();

    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.arrangement.order(), ["all-inboxes", "flagged", "all-sent", "all-mail"]);
    assert_eq!(kept.arrangement.closed().count(), 0);
}

#[test]
fn preferences_that_cant_be_written_say_so_once_however_many_changes_fail() {
    let folder = tempfile::tempdir().unwrap();
    // A file where the preferences' folder would be: nothing can be written inside it.
    let blocked = folder.path().join("blocked");
    fs::write(&blocked, "").unwrap();
    let (mut preferences, _) = Preferences::start(Prefs::at(blocked.join("prefs.json")), wake());
    preferences.keep(Preference::Sidebar(vec!["flagged"], Vec::new()));
    preferences.keep(Preference::Sidebar(vec!["all-mail"], Vec::new()));
    preferences.close();

    let why = preferences.failure().expect("it says why");
    assert!(why.starts_with("Ore couldn’t keep your preferences: "), "{why}");
    assert_eq!(preferences.failure(), None);
}

#[test]
fn closing_twice_waits_once() {
    let (mut preferences, _) = Preferences::start(Prefs::memory(), wake());
    preferences.close();
    preferences.close();
    // Closed, a change goes nowhere and nothing waits for it.
    preferences.keep(Preference::Sidebar(vec!["flagged"], Vec::new()));
    assert_eq!(preferences.failure(), None);
}
