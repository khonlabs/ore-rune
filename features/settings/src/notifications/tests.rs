use ore_core::Platform;
use rune::Runtime;

use super::{NotificationAccess, purpose, system_settings, why_unavailable};
use crate::Choice;
use crate::tests::{Host, element, opened, settle, shown};

/// What stands in the way, as the row under the switch says it.
fn words(rt: &Runtime<Host>) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some("settings-notifications-detail")).and_then(|e| e.text)
}

/// General, open, the system having said `access`.
fn general(access: Option<NotificationAccess>) -> Runtime<Host> {
    let mut rt = opened();
    rt.state.notification_access = access;
    rt.invalidate();
    settle(&mut rt);
    rt
}

#[test]
fn new_mail_is_told_of_until_the_person_turns_it_off() {
    let mut rt = general(None);
    assert!(rt.state.choices.notify_new_mail);
    rt.click("settings-notify-new-mail");
    settle(&mut rt);
    assert_eq!(rt.state.made, [Choice::NotifyNewMail(false)]);
    rt.click("settings-notify-new-mail");
    settle(&mut rt);
    assert!(rt.state.choices.notify_new_mail);
}

#[test]
fn events_alert_until_the_person_turns_it_off() {
    let mut rt = general(None);
    assert!(rt.state.choices.event_alerts);
    rt.click("settings-event-alerts");
    settle(&mut rt);
    assert_eq!(rt.state.made, [Choice::EventAlerts(false)]);
    assert!(!rt.state.choices.event_alerts);
}

#[test]
fn nothing_stands_in_the_way_while_the_system_shows_them_or_hasnt_said() {
    for access in [None, Some(NotificationAccess::Allowed)] {
        let rt = general(access);
        assert!(shown(&rt, "settings-notify-new-mail"));
        assert!(shown(&rt, "settings-event-alerts"));
        assert_eq!(words(&rt), None, "{access:?}");
    }
}

#[test]
fn notifications_the_person_turned_off_for_ore_are_turned_back_on_in_the_systems_settings() {
    let mut rt = general(Some(NotificationAccess::Denied));
    let both = "to be told of new mail and alerted before events";
    match system_settings(Platform::current()) {
        Some(settings) => {
            assert_eq!(words(&rt), Some(format!("Allow them in {settings} {both}.")));
            rt.click("settings-notifications-open");
            settle(&mut rt);
            assert_eq!(rt.state.notification_settings, 1);
        }
        None => {
            assert_eq!(words(&rt), Some(format!("Allow them in your desktop’s settings {both}.")));
            assert!(!shown(&rt, "settings-notifications-open"), "nowhere for Ore to open");
        }
    }

    rt.click("settings-notify-new-mail");
    settle(&mut rt);
    assert!(words(&rt).is_some_and(|words| words.ends_with("to be alerted before events.")), "events still alert");
    rt.click("settings-event-alerts");
    settle(&mut rt);
    assert_eq!(words(&rt), None, "both off in Ore, nothing stands in their way");
}

#[test]
fn the_way_back_says_what_notifications_are_turned_on_for() {
    assert_eq!(purpose(true, false), "to be told of new mail");
    assert_eq!(purpose(false, true), "to be alerted before events");
    assert_eq!(purpose(true, true), "to be told of new mail and alerted before events");
}

#[test]
fn a_system_that_shows_none_of_ores_notifications_says_why() {
    let rt = general(Some(NotificationAccess::Unavailable));
    assert_eq!(words(&rt).as_deref(), Some(why_unavailable(Platform::current())));
    assert!(!shown(&rt, "settings-notifications-open"));
}

#[test]
fn each_platform_names_its_own_settings() {
    assert_eq!(system_settings(Platform::Mac), Some("System Settings"));
    assert_eq!(system_settings(Platform::Windows), Some("Settings"));
    assert_eq!(system_settings(Platform::Linux), None, "no one settings app Ore can open at its page");
    for platform in [Platform::Mac, Platform::Windows, Platform::Linux] {
        assert!(why_unavailable(platform).ends_with('.'), "{platform:?}");
    }
}
