use jiff::ToSpan;
use jiff::civil::date;
use ore_calendar::event::{EventId, Response};
use ore_calendar::time::EventTime;
use ore_ui::keys::Press;
use rune::{Key, KeyEvent, KeyPlatform, Mods, Runtime};

use super::*;
use crate::tests::{Host, OWN, TEAM, at, element, host, meeting, settle, shown, time_of, today, window};
use crate::when;

/// Presses `key` with `mods` as the window hands it to the calendar while it shows, with no single
/// key: a chord. True when the calendar did something with it.
fn press(rt: &mut Runtime<Host>, key: Key, mods: Mods) -> bool {
    hand_over(rt, &KeyEvent { key, mods }, None)
}

/// Types `key` on its own as the window hands it over while single keys act.
fn type_key(rt: &mut Runtime<Host>, key: char) -> bool {
    hand_over(rt, &KeyEvent { key: Key::Text(key.to_string()), mods: Mods::default() }, Some(key))
}

fn hand_over(rt: &mut Runtime<Host>, event: &KeyEvent, single: Option<char>) -> bool {
    let mut done = false;
    rt.update(|host, tx| {
        done = command_for(&host.keymap, Press::new(event, single), tx).is_some_and(|command| run(host, command, tx));
    });
    settle(rt);
    done
}

/// ⌘ on a Mac, Ctrl elsewhere.
fn command() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

fn kind(rt: &Runtime<Host>) -> Kind {
    rt.state.half.browsing().kind()
}

fn anchor(rt: &Runtime<Host>) -> jiff::civil::Date {
    rt.state.half.browsing().anchor()
}

#[test]
fn google_calendars_single_keys_show_the_views_and_move_through_the_pages() {
    let mut rt = window(host(Kind::Week));
    assert!(type_key(&mut rt, 'm'));
    assert_eq!(kind(&rt), Kind::Month);
    assert!(!type_key(&mut rt, 'm'), "the month shows already");
    for (key, view) in [('d', Kind::Day), ('y', Kind::Year), ('a', Kind::Schedule), ('w', Kind::Week)] {
        assert!(type_key(&mut rt, key));
        assert_eq!(kind(&rt), view);
    }
    assert_eq!(rt.state.kept, [Kind::Month, Kind::Day, Kind::Year, Kind::Schedule, Kind::Week], "each kept");

    type_key(&mut rt, 'd');
    assert!(type_key(&mut rt, 'j'));
    assert_eq!(anchor(&rt), today() + 1.day());
    type_key(&mut rt, 'k');
    type_key(&mut rt, 'k');
    assert_eq!(anchor(&rt), today() - 1.day());
    assert!(type_key(&mut rt, 't'));
    assert_eq!(anchor(&rt), today());
    assert!(!type_key(&mut rt, 'e'), "no event is picked to open");
}

#[test]
fn apple_calendars_chords_do_the_same() {
    let mut rt = window(host(Kind::Week));
    assert!(press(&mut rt, Key::Command('3'), command()));
    assert_eq!(kind(&rt), Kind::Month);
    assert!(press(&mut rt, Key::Command('1'), command()));
    assert_eq!(kind(&rt), Kind::Day);

    let next = match KeyPlatform::current() {
        KeyPlatform::Mac => (Key::Right, Mods { cmd: true, alt: true, ..Mods::default() }),
        _ => (Key::PageDown, Mods { ctrl: true, cmd: true, ..Mods::default() }),
    };
    assert!(press(&mut rt, next.0, next.1));
    assert_eq!(anchor(&rt), today() + 1.day());
    assert!(!press(&mut rt, Key::Command('t'), command()), "⌘T is the window's, for another tab");
}

#[test]
fn today_ends_a_search_even_on_today() {
    let mut rt = window(host(Kind::Week));
    rt.update(|host, _| host.half.search_for("standup"));
    assert!(type_key(&mut rt, 't'));
    assert!(!rt.state.half.is_searching());
}

/// Where the line at the time it is now is drawn, once it is inside the hours that show.
fn now_shows(rt: &Runtime<Host>) -> Option<f32> {
    let ([_, top, _, height], line) = (element(rt, "hours").rect, element(rt, "now").rect[1]);
    (line >= top && line < top + height).then_some(line)
}

/// A week whose hours are as tall as they get: seven or so show at a time.
fn tall_hours() -> Host {
    let mut host = host(Kind::Week);
    while let Some(taller) = host.choices.hour_height.taller() {
        host.choices.hour_height = taller;
    }
    host
}

#[test]
fn today_brings_now_into_sight_and_leaves_hours_that_show_it_as_they_are() {
    let mut rt = window(tall_hours());
    let line = now_shows(&rt).expect("the week opens on now");
    assert!(type_key(&mut rt, 't'), "the hours may be scrolled away from now");
    settle(&mut rt);
    assert_eq!(now_shows(&rt), Some(line));

    let hour = rt.state.choices.hour_height.points();
    for far in [0.0, 24.0] {
        rt.update(|_, tx| tx.scroll_to_y("hours", far * hour));
        settle(&mut rt);
        assert_eq!(now_shows(&rt), None);
        assert!(type_key(&mut rt, 't'));
        settle(&mut rt);
        assert!(now_shows(&rt).is_some(), "from {far} o’clock");

        rt.update(|host, tx| {
            host.half.browsing_mut().step(1);
            tx.scroll_to_y("hours", far * hour);
        });
        settle(&mut rt);
        assert!(type_key(&mut rt, 't'));
        settle(&mut rt);
        assert_eq!(anchor(&rt), today());
        assert!(now_shows(&rt).is_some(), "from {far} o’clock of another week");
    }
}

#[test]
fn zooming_makes_the_hours_taller_or_shorter_while_the_day_or_the_week_shows() {
    let mut rt = window(host(Kind::Week));
    let height = |rt: &Runtime<Host>| rt.state.choices.hour_height.whole();
    assert!(press(&mut rt, Key::Command('+'), command()));
    assert_eq!(height(&rt), 56);
    assert!(press(&mut rt, Key::Command('='), command()), "⌘= too, ⌘+ without Shift");
    assert_eq!(height(&rt), 64);
    assert!(press(&mut rt, Key::Command('-'), command()));
    assert_eq!(height(&rt), 56);
    assert!(press(&mut rt, Key::Command('0'), command()));
    assert_eq!(height(&rt), 48);
    assert!(!press(&mut rt, Key::Command('0'), command()), "the actual size already");

    type_key(&mut rt, 'm');
    assert!(!press(&mut rt, Key::Command('+'), command()), "the month has no hours");
    assert_eq!(height(&rt), 48);
    let event = KeyEvent { key: Key::Command('+'), mods: command() };
    let mut claimed = false;
    rt.update(|host, tx| claimed = command_for(&host.keymap, Press::new(&event, None), tx).is_some());
    assert!(claimed, "the key is the calendar's still, for the mail's text not to grow behind it");
}

#[test]
fn zooming_keeps_the_time_in_the_middle_of_the_hours_there() {
    let mut rt = window(host(Kind::Week));
    let middle = |rt: &Runtime<Host>| {
        let ([_, top, _, height], days) = (element(rt, "hours").rect, element(rt, "day-columns").rect[1]);
        (top + height / 2.0 - days) / rt.state.choices.hour_height.points()
    };
    // Far enough from midnight for the hours to scroll as far as it takes, however tall.
    rt.update(|_, tx| tx.scroll_to_y("hours", 5.0 * 48.0));
    settle(&mut rt);
    let at = middle(&rt);
    for zoom in ['+', '+', '-', '+', '+', '+', '0'] {
        assert!(press(&mut rt, Key::Command(zoom), command()));
        assert!((middle(&rt) - at).abs() < 0.05, "{zoom}: {at} became {}", middle(&rt));
    }
}

#[test]
fn the_keys_leave_the_event_picked_alone_while_a_search_covers_the_page() {
    let mut rt = window(host(Kind::Week));
    let standup = EventId { calendar: OWN, event: "Standup".to_owned(), instance: None };
    rt.update(|host, _| {
        host.half.browsing_mut().pick(Some(standup.clone()));
        host.half.search_for("offsite");
    });
    settle(&mut rt);
    let commands = [
        Command::OpenEvent,
        Command::Edit,
        Command::Duplicate,
        Command::Copy,
        Command::Cut,
        Command::Delete,
        Command::Deselect,
        Command::Nudge(Nudge::Later),
        Command::ZoomIn,
    ];
    for command in commands {
        assert!(!offered(&rt, command).1, "{command:?}");
        let mut done = true;
        rt.update(|host, tx| done = run(host, command, tx));
        assert!(!done, "{command:?}");
    }
    assert_eq!(time_of(&rt, &standup), utc("2026-12-08T09:00:00Z", "2026-12-08T09:15:00Z"));

    assert!(offered(&rt, Command::Show(Kind::Week)).1, "the week is behind the search");
    assert!(type_key(&mut rt, 'w'));
    assert!(!rt.state.half.is_searching());
    assert_eq!(picked(&rt).as_deref(), Some("Standup"), "in sight again, picked as it was");
}

#[test]
fn the_menu_offers_what_would_do_something_now() {
    let mut rt = window(host(Kind::Week));
    let enabled =
        |rt: &Runtime<Host>| offers(&rt.state).into_iter().filter(|o| o.enabled).map(|o| o.title).collect::<Vec<_>>();
    assert_eq!(
        enabled(&rt),
        [
            "New Event",
            "Quick Event",
            "Day",
            "Month",
            "Year",
            "Schedule",
            "Go to Today",
            "Go to Date…",
            "Previous Week",
            "Next Week",
            "Refresh Calendars",
            "Zoom In",
            "Zoom Out",
            "Next Event",
            "Previous Event"
        ],
        "not the week, which shows, nor the actual size, which it is"
    );
    let day = offers(&rt.state).into_iter().find(|offer| offer.command == Command::Show(Kind::Day)).unwrap();
    assert_eq!(day.keys.menu_key(), "mod+1".parse().ok());

    type_key(&mut rt, 'a');
    type_key(&mut rt, 'j');
    rt.update(|host, _| host.statuses.clear());
    assert_eq!(
        enabled(&rt),
        [
            "New Event",
            "Quick Event",
            "Day",
            "Week",
            "Month",
            "Year",
            "Go to Today",
            "Go to Date…",
            "Previous Four Weeks",
            "Next Four Weeks"
        ],
        "the schedule has no hours, and no service is there to ask"
    );
}

#[test]
fn refresh_asks_the_calendar_services_while_there_are_any() {
    let mut rt = window(host(Kind::Week));
    let shift_command = Mods { shift: true, cmd: true, ..Mods::default() };
    assert!(press(&mut rt, Key::Command('r'), command()));
    assert!(press(&mut rt, Key::Command('n'), shift_command));
    assert_eq!(rt.state.refreshed, 2);
    rt.update(|host, _| host.statuses.clear());
    assert!(!press(&mut rt, Key::Command('r'), command()));
    assert!(!press(&mut rt, Key::Command('n'), shift_command));
}

#[test]
fn settings_lists_every_key_under_calendar() {
    let group = shortcuts(&Keymap::default());
    assert_eq!(group.title, "Calendar");
    let does: Vec<&str> = group.shortcuts.iter().map(|shortcut| shortcut.does).collect();
    assert_eq!(
        does,
        [
            "New Event",
            "Quick Event",
            "Save Event",
            "Day",
            "Week",
            "Month",
            "Year",
            "Schedule",
            "Go to Today",
            "Go to Date…",
            "Previous",
            "Next",
            "Refresh Calendars",
            "Zoom In",
            "Zoom Out",
            "Actual Size",
            "Next Event",
            "Previous Event",
            "Open Event",
            "Edit Event",
            "Duplicate Event",
            "Join Video Call",
            "Email Guests…",
            "Accept",
            "Maybe",
            "Decline",
            "Move 15 Minutes Earlier",
            "Move 15 Minutes Later",
            "Move to the Day Before",
            "Move to the Day After",
            "Delete Event",
            "Deselect Event",
            "Copy Event",
            "Cut Event",
            "Paste Event"
        ]
    );
    assert_eq!(group.shortcuts[0].keys.single, Some('c'));
    assert_eq!(group.shortcuts[8].keys.single, Some('t'));
    assert_eq!(group.shortcuts[9].keys.single, Some('g'));
}

#[test]
fn a_command_answers_to_the_persons_own_key_and_the_menu_bar_offers_it() {
    let mut rt = window(host(Kind::Week));
    let change = |name, keys| ore_ui::keys::Change { name, keys: Some(keys) };
    rt.update(|host, _| {
        host.keymap.change(change("calendar.month", Keys::single('x')));
        host.keymap.change(change("calendar.copy-event", Keys::chords(&[super::command('k')])));
    });
    assert!(!type_key(&mut rt, 'm'), "the key it came with is nobody’s now");
    assert!(type_key(&mut rt, 'x'));
    assert_eq!(kind(&rt), Kind::Month);

    let keys_of = |command| offers(&rt.state).into_iter().find(|offer| offer.command == command).unwrap().keys;
    assert_eq!(keys_of(Command::Show(Kind::Month)), Keys::single('x'));
    assert_eq!(keys_of(Command::Copy), Keys::chords(&[super::command('k')]), "no longer the text’s Copy");
    assert!(keys_of(Command::Paste).is_none(), "⌘V is the text’s Paste");
}

#[test]
fn the_window_is_left_the_keys_the_calendar_has_no_use_for() {
    let mut keymap = Keymap::default();
    let new_message = NEW_EVENT.keys;
    assert!(left_of(new_message, &keymap).is_none());
    keymap.change(ore_ui::keys::Change { name: NEW_EVENT.name, keys: Some(Keys::single('c')) });
    assert_eq!(left_of(new_message, &keymap), Keys::chords(&[super::command('n')]));
}

#[test]
fn open_event_shows_the_details_of_the_event_picked_again_and_escape_lets_go_of_it() {
    let mut rt = window(host(Kind::Week));
    let standup = EventId { calendar: OWN, event: "Standup".to_owned(), instance: None };
    assert!(!press(&mut rt, Key::Command('o'), command()), "nothing is picked");
    rt.update(|host, _| host.half.browsing_mut().pick(Some(standup.clone())));
    let open = |rt: &Runtime<Host>| offers(&rt.state).into_iter().find(|offer| offer.command == Command::OpenEvent);
    assert!(open(&rt).is_some_and(|offer| offer.enabled));
    assert!(type_key(&mut rt, 'e'));
    assert_eq!(rt.state.half.browsing().details(), Some(&standup));
    assert!(!press(&mut rt, Key::Command('o'), command()), "its details show already");
    assert!(open(&rt).is_some_and(|offer| !offer.enabled));

    assert!(press(&mut rt, Key::Escape, Mods::default()));
    assert_eq!(rt.state.half.browsing().picked(), None);
    assert!(!press(&mut rt, Key::Escape, Mods::default()), "nothing is left to let go of");
}

#[test]
fn the_event_menu_offers_what_may_be_done_with_the_event_picked() {
    let mut rt = window(host(Kind::Week));
    let events =
        [Command::JoinCall, Command::EmailGuests, Command::Accept, Command::Maybe, Command::Decline, Command::Delete];
    let enabled = |rt: &Runtime<Host>| {
        let offers = offers(&rt.state).into_iter().filter(|offer| offer.enabled && events.contains(&offer.command));
        offers.map(|offer| offer.title).collect::<Vec<_>>()
    };
    assert!(enabled(&rt).is_empty(), "nothing is picked");

    let review = EventId { calendar: OWN, event: "Design review".to_owned(), instance: None };
    rt.update(|host, _| host.half.browsing_mut().pick(Some(review.clone())));
    assert_eq!(enabled(&rt), ["Accept", "Maybe", "Decline", "Delete Event"], "no call, no guests but the person");
    assert!(!press(&mut rt, Key::Command('j'), Mods { shift: true, cmd: true, ..Mods::default() }), "no call");

    rt.update(|host, tx| assert!(run(host, Command::Maybe, tx)));
    assert_eq!(rt.state.store.event(&review).unwrap().my_response(), Some(Response::Tentative));
}

#[test]
fn delete_and_backspace_delete_the_event_picked() {
    let mut rt = window(host(Kind::Week));
    assert!(!press(&mut rt, Key::Backspace, Mods::default()), "nothing is picked");
    for (remote, key, mods) in [
        ("Standup", Key::Backspace, Mods::default()),
        ("Late call", Key::Delete, Mods::default()),
        ("Design review", Key::Backspace, command()),
    ] {
        let id = EventId { calendar: OWN, event: remote.to_owned(), instance: None };
        rt.update(|host, _| host.half.browsing_mut().pick(Some(id.clone())));
        assert!(press(&mut rt, key, mods), "{remote}");
        assert!(rt.state.store.occurrence(&id).is_none(), "{remote} is gone");
        assert_eq!(rt.state.half.browsing().picked(), None);
    }
}

/// What the menu offers `command` as now: its title, and whether it would do anything.
fn offered(rt: &Runtime<Host>, command: Command) -> (&'static str, bool) {
    let offer = offers(&rt.state).into_iter().find(|offer| offer.command == command).unwrap();
    (offer.title, offer.enabled)
}

#[test]
fn c_or_command_n_opens_a_new_event_and_command_s_adds_it() {
    let mut rt = window(host(Kind::Week));
    assert_eq!(offered(&rt, Command::Save), ("Save Event", false), "nothing to save");
    assert!(!press(&mut rt, Key::Command('s'), command()));

    assert!(type_key(&mut rt, 'c'));
    assert!(rt.state.half.editor.is_open());
    assert_eq!(offered(&rt, Command::Save), ("Add Event", true), "a new event can be added as it is");
    let new = rt.state.half.editor.editor().unwrap().draft().event().clone();
    assert!(press(&mut rt, Key::Command('s'), command()));
    assert!(!rt.state.half.editor.is_open(), "added: the editor closes");
    assert!(rt.state.store.event(&EventId { calendar: OWN, event: new.remote, instance: None }).is_some());

    assert!(press(&mut rt, Key::Command('n'), command()), "⌘N, Apple Calendar's");
    assert!(rt.state.half.editor.is_open());
}

#[test]
fn command_e_edits_the_event_picked_and_command_d_copies_it() {
    let mut rt = window(host(Kind::Week));
    assert!(!press(&mut rt, Key::Command('e'), command()), "nothing is picked");
    let standup = EventId { calendar: OWN, event: "Standup".to_owned(), instance: None };
    rt.update(|host, _| host.half.browsing_mut().pick(Some(standup.clone())));
    assert_eq!(offered(&rt, Command::Edit), ("Edit Event", true));
    assert!(press(&mut rt, Key::Command('e'), command()));
    assert!(rt.state.half.editor.edits(&standup));
    assert_eq!(offered(&rt, Command::Edit), ("Edit Event", false), "it is open already");
    assert!(!press(&mut rt, Key::Command('e'), command()));
    assert_eq!(offered(&rt, Command::Save), ("Save Event", false), "nothing changed yet");

    assert!(press(&mut rt, Key::Command('d'), command()), "nothing changed: the copy opens at once");
    let editor = rt.state.half.editor.editor().unwrap();
    assert!(editor.draft().is_new());
    assert_eq!(editor.draft().event().title, "Standup");
}

#[test]
fn while_the_editor_is_open_what_would_change_the_event_behind_it_waits() {
    let mut rt = window(host(Kind::Week));
    let review = EventId { calendar: OWN, event: "Design review".to_owned(), instance: None };
    rt.update(|host, _| host.half.browsing_mut().pick(Some(review.clone())));
    assert!(type_key(&mut rt, 'c'));
    for command in [Command::OpenEvent, Command::Accept, Command::Maybe, Command::Decline, Command::Delete] {
        assert!(!offered(&rt, command).1, "{command:?}");
        let mut done = true;
        rt.update(|host, tx| done = run(host, command, tx));
        assert!(!done, "{command:?}");
    }
    assert!(!press(&mut rt, Key::Backspace, Mods::default()), "a key pressed in the editor deletes nothing");
    assert!(rt.state.store.occurrence(&review).is_some());
    assert_eq!(rt.state.store.event(&review).unwrap().my_response(), Some(Response::Declined));
}

/// ⌥ on a Mac, Alt elsewhere.
fn option() -> Mods {
    Mods { alt: true, ..Mods::default() }
}

fn utc(start: &str, end: &str) -> EventTime {
    EventTime::timed(at(start), at(end), Some("UTC"))
}

#[test]
fn option_and_an_arrow_move_the_event_picked_a_quarter_hour_or_a_day() {
    let mut rt = window(host(Kind::Week));
    assert!(!press(&mut rt, Key::Down, option()), "nothing is picked");
    let standup = EventId { calendar: OWN, event: "Standup".to_owned(), instance: None };
    rt.update(|host, _| host.half.browsing_mut().pick(Some(standup.clone())));
    assert_eq!(offered(&rt, Command::Nudge(Nudge::Later)), ("Move 15 Minutes Later", true));
    assert!(press(&mut rt, Key::Down, option()));
    assert_eq!(time_of(&rt, &standup), utc("2026-12-08T09:15:00Z", "2026-12-08T09:30:00Z"));
    assert!(press(&mut rt, Key::Right, option()));
    assert_eq!(time_of(&rt, &standup), utc("2026-12-09T09:15:00Z", "2026-12-09T09:30:00Z"));
    assert!(press(&mut rt, Key::Up, option()));
    assert!(press(&mut rt, Key::Left, option()));
    assert_eq!(time_of(&rt, &standup), utc("2026-12-08T09:00:00Z", "2026-12-08T09:15:00Z"), "back where it was");
    assert_eq!(rt.state.half.browsing().picked(), Some(&standup), "still picked");

    let offsite = EventId { calendar: TEAM, event: "Offsite".to_owned(), instance: None };
    rt.update(|host, _| host.half.browsing_mut().pick(Some(offsite.clone())));
    assert_eq!(offered(&rt, Command::Nudge(Nudge::Earlier)), ("Move 15 Minutes Earlier", false), "whole days");
    assert!(!press(&mut rt, Key::Up, option()));
    assert!(press(&mut rt, Key::Right, option()));
    assert_eq!(time_of(&rt, &offsite), EventTime::AllDay { start: date(2026, 12, 11), end: date(2026, 12, 13) });

    let review = EventId { calendar: OWN, event: "Design review".to_owned(), instance: None };
    rt.update(|host, _| host.half.browsing_mut().pick(Some(review.clone())));
    let nudges = [Nudge::Earlier, Nudge::Later, Nudge::DayBefore, Nudge::DayAfter];
    assert!(nudges.iter().all(|&nudge| !offered(&rt, Command::Nudge(nudge)).1), "Ploy decides when it is");
    assert!(!press(&mut rt, Key::Right, option()));
    assert_eq!(time_of(&rt, &review), utc("2026-12-09T14:00:00Z", "2026-12-09T15:00:00Z"));
}

#[test]
fn hiding_the_calendar_of_the_event_picked_lets_go_of_it_and_the_keys_leave_it_alone() {
    let mut rt = window(host(Kind::Week));
    let offsite = EventId { calendar: TEAM, event: "Offsite".to_owned(), instance: None };
    rt.update(|host, _| host.half.browsing_mut().open(offsite.clone()));
    settle(&mut rt);
    crate::tests::click(&mut rt, &crate::sidebar::calendar_key(TEAM));
    assert_eq!(rt.state.half.browsing().picked(), None, "out of sight, its details with it");
    assert!(!press(&mut rt, Key::Right, option()), "nothing to move");
    assert!(!press(&mut rt, Key::Backspace, Mods::default()), "nor to delete");
    assert_eq!(time_of(&rt, &offsite), EventTime::AllDay { start: date(2026, 12, 10), end: date(2026, 12, 12) });

    let standup = EventId { calendar: OWN, event: "Standup".to_owned(), instance: None };
    rt.update(|host, _| host.half.browsing_mut().pick(Some(standup.clone())));
    crate::tests::click(&mut rt, &crate::sidebar::calendar_key(TEAM));
    assert_eq!(rt.state.half.browsing().picked(), Some(&standup), "another calendar's showing leaves it be");
}

#[test]
fn a_nudge_waits_while_the_editor_is_open() {
    let mut rt = window(host(Kind::Week));
    let standup = EventId { calendar: OWN, event: "Standup".to_owned(), instance: None };
    rt.update(|host, _| host.half.browsing_mut().pick(Some(standup.clone())));
    assert!(type_key(&mut rt, 'c'));
    assert!(!offered(&rt, Command::Nudge(Nudge::Later)).1);
    assert!(!press(&mut rt, Key::Down, option()));
    assert_eq!(time_of(&rt, &standup), utc("2026-12-08T09:00:00Z", "2026-12-08T09:15:00Z"));
}

fn picked(rt: &Runtime<Host>) -> Option<String> {
    rt.state.half.browsing().picked().map(|id| id.event.clone())
}

fn shift_tab() -> (Key, Mods) {
    (Key::Tab, Mods { shift: true, ..Mods::default() })
}

#[test]
fn the_arrows_and_tab_pick_the_events_the_page_draws_in_turn_and_return_opens_one() {
    let mut rt = window(host(Kind::Week));
    assert_eq!(offered(&rt, Command::PreviousEvent), ("Previous Event", true), "the last, going back");
    assert!(press(&mut rt, Key::Down, Mods::default()), "none picked: the first");
    assert_eq!(picked(&rt).as_deref(), Some("Standup"));
    assert!(press(&mut rt, Key::Down, Mods::default()));
    assert_eq!(picked(&rt).as_deref(), Some("Design review"));
    assert!(press(&mut rt, Key::Tab, Mods::default()));
    assert_eq!(picked(&rt).as_deref(), Some("Offsite"), "on Thursday and Friday, once");
    assert!(press(&mut rt, Key::Tab, Mods::default()));
    assert_eq!(picked(&rt).as_deref(), Some("Late call"));
    assert_eq!(offered(&rt, Command::NextEvent), ("Next Event", false));
    assert!(!press(&mut rt, Key::Tab, Mods::default()), "past the end: Tab moves on through the window");
    assert_eq!(picked(&rt).as_deref(), Some("Late call"));

    let (key, mods) = shift_tab();
    assert!(press(&mut rt, key, mods));
    assert_eq!(picked(&rt).as_deref(), Some("Offsite"));
    assert!(press(&mut rt, Key::Enter, Mods::default()), "Return opens it");
    assert_eq!(rt.state.half.browsing().details().map(|id| id.event.as_str()), Some("Offsite"));
    assert!(press(&mut rt, Key::Up, Mods::default()));
    let details = rt.state.half.browsing().details().map(|id| id.event.clone());
    assert_eq!(details.as_deref(), Some("Design review"), "the details go along, as a press on another shows its");
    assert!(shown(&rt, "calendar-details"));
    assert!(press(&mut rt, Key::Up, Mods::default()));
    assert!(!press(&mut rt, Key::Up, Mods::default()), "before the first");
    assert_eq!(picked(&rt).as_deref(), Some("Standup"));
}

#[test]
fn picking_from_the_keyboard_scrolls_the_event_into_view() {
    let mut host = host(Kind::Week);
    host.choices.hour_height = host.choices.hour_height.taller().and_then(HourHeight::taller).unwrap();
    let mut rt = window(host);
    let late = EventId { calendar: OWN, event: "Late call".to_owned(), instance: None };
    let hours = element(&rt, "hours").rect;
    let seen = |rt: &Runtime<Host>| {
        let [_, top, _, height] = element(rt, &when::event_key_on(&late, date(2026, 12, 11))).rect;
        top >= hours[1] && top + height <= hours[1] + hours[3]
    };
    assert!(!seen(&rt), "at 11 at night, below the working day");
    let (key, mods) = shift_tab();
    assert!(press(&mut rt, key, mods), "the last");
    assert_eq!(picked(&rt).as_deref(), Some("Late call"));
    settle(&mut rt);
    assert!(seen(&rt), "scrolled to");

    rt.update(|_, tx| tx.scroll_to_y("hours", 0.0));
    settle(&mut rt);
    assert!(!seen(&rt), "scrolled away");
    assert!(press(&mut rt, Key::Enter, Mods::default()));
    settle(&mut rt);
    assert!(seen(&rt), "back for its details to hang from");
}

#[test]
fn the_left_and_right_arrows_step_the_pages_either_side() {
    let mut rt = window(host(Kind::Week));
    assert!(press(&mut rt, Key::Right, Mods::default()));
    assert_eq!(anchor(&rt), today() + 1.week());
    assert!(press(&mut rt, Key::Left, Mods::default()));
    assert!(press(&mut rt, Key::Left, Mods::default()));
    assert_eq!(anchor(&rt), today() - 1.week());
    let previous = offers(&rt.state).into_iter().find(|offer| offer.command == Command::Previous).unwrap();
    assert_ne!(previous.keys.menu_key(), "left".parse().ok(), "the menu shows the chord, not the arrow");
}

#[test]
fn the_keyboard_passes_over_what_a_month_folds_away_until_its_day_is_listed() {
    let mut host = host(Kind::Month);
    let crowd: Vec<_> = (0..8)
        .map(|hour| {
            let (start, end) = (format!("2026-12-08T1{hour}:00:00Z"), format!("2026-12-08T1{hour}:30:00Z"));
            meeting(OWN, &format!("Crowd {hour}"), &start, &end)
        })
        .collect();
    let page = ore_calendar::store::EventPage { calendar: OWN, events: crowd, removed: Vec::new(), listing: None };
    host.store.apply_events(page);
    let mut rt = window(host);
    let tabbed = |rt: &mut Runtime<Host>| {
        rt.update(|host, _| host.half.browsing_mut().pick(None));
        let mut order = Vec::new();
        while press(rt, Key::Tab, Mods::default()) {
            order.push(picked(rt).unwrap());
        }
        order
    };
    let folded = |rt: &Runtime<Host>, remote: &str| {
        let id = EventId { calendar: OWN, event: remote.to_owned(), instance: None };
        !shown(rt, &when::event_key_on(&id, date(2026, 12, 8)))
    };
    let order = tabbed(&mut rt);
    let tuesday: Vec<String> = (0..8).map(|hour| format!("Crowd {hour}")).collect();
    let showing: Vec<&String> = tuesday.iter().filter(|remote| !folded(&rt, remote)).collect();
    assert!(showing.len() < tuesday.len(), "Tuesday is crowded: {showing:?}");
    let crowd: Vec<&String> = order.iter().filter(|remote| remote.starts_with("Crowd")).collect();
    assert_eq!(crowd, showing, "only what shows");

    rt.update(|host, _| host.half.browsing_mut().list_day(date(2026, 12, 8)));
    settle(&mut rt);
    let order = tabbed(&mut rt);
    assert_eq!(order[..9], [&["Standup".to_owned()], &tuesday[..]].concat(), "listed beside the month");
}

#[test]
fn the_year_and_a_search_draw_no_event_to_pick_but_a_day_listed_beside_the_year() {
    let mut rt = window(host(Kind::Year));
    assert!(!press(&mut rt, Key::Down, Mods::default()));
    rt.update(|host, _| host.half.browsing_mut().list_day(date(2026, 12, 8)));
    settle(&mut rt);
    assert!(press(&mut rt, Key::Down, Mods::default()));
    assert_eq!(picked(&rt).as_deref(), Some("Standup"));
    assert!(!press(&mut rt, Key::Down, Mods::default()), "the day's only event");

    let mut rt = window(host(Kind::Week));
    rt.update(|host, _| host.half.search_for("standup"));
    settle(&mut rt);
    assert!(!press(&mut rt, Key::Down, Mods::default()), "what the search finds shows in the page's place");
}
