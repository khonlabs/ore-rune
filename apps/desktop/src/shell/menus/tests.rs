use std::collections::HashSet;
use std::sync::mpsc;

use jiff::ToSpan;
use ore_calendar::EventId;
use ore_core::{MessageId, Scope, fixture};
use ore_feature_calendar::Kind;
use ore_feature_composer::{self as composer, Field};
use ore_feature_reader::{self as reader, Act};
use ore_feature_settings::{Choice, Page};
use ore_ui::format;
use ore_ui::keys::Keys;
use rune::{Key, Mods, Runtime};

use super::*;
use crate::app::DemoUpdates;
use crate::shell::shortcuts;
use crate::testing::{demo, press, reading, settle, told, window};

/// Ore with the first message of the personal Inbox open, and read.
fn reading_inbox() -> (Runtime<App>, mpsc::Receiver<()>, MessageId) {
    let (app, open) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken, open)
}

/// Ore with the calendar showing, on today's week, and a message open behind it.
fn calendar_showing() -> (Runtime<App>, mpsc::Receiver<()>) {
    let (mut rt, woken, _) = reading_inbox();
    rt.update(|app, _| app.show_half(Half::Calendar));
    settle(&mut rt, &woken);
    (rt, woken)
}

/// The titles of the items that are on.
fn on_now(rt: &Runtime<App>) -> Vec<&'static str> {
    items(&bar(&rt.state)).iter().filter(|offer| offer.enabled).map(|offer| offer.title).collect()
}

/// A menu's lines as they read: an item by its title, a separator as "—", a submenu by its title
/// and its items'.
fn lines(menu: &Menu) -> Vec<String> {
    menu.entries
        .iter()
        .map(|entry| match entry {
            Entry::Item(offer) => offer.title.to_owned(),
            Entry::Submenu(title, offers) => {
                let titles: Vec<&str> = offers.iter().map(|offer| offer.title).collect();
                format!("{title} › {}", titles.join(", "))
            }
            Entry::Separator => "—".to_owned(),
        })
        .collect()
}

/// Every item of the bar, those of its submenus among them.
fn items(menus: &[Menu]) -> Vec<Offer<Does>> {
    let mut items = Vec::new();
    for entry in menus.iter().flat_map(|menu| &menu.entries) {
        match entry {
            Entry::Item(offer) => items.push(*offer),
            Entry::Submenu(_, offers) => items.extend(offers),
            Entry::Separator => {}
        }
    }
    items
}

/// Whether the item titled `title` is on.
fn on(rt: &Runtime<App>, title: &str) -> bool {
    let items = items(&bar(&rt.state));
    items.iter().find(|offer| offer.title == title).unwrap_or_else(|| panic!("no {title} in the bar")).enabled
}

/// Picks the item running `does`, as the person picks it from the bar.
fn pick(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, does: Does) -> bool {
    let mut ran = false;
    rt.update(|app, tx| ran = run(app, does, tx));
    settle(rt, woken);
    ran
}

#[test]
fn the_bar_is_laid_out_as_a_mac_mail_apps() {
    let (rt, _woken, _) = reading_inbox();
    let menus = bar(&rt.state);
    let names: Vec<Option<&str>> = menus.iter().map(|menu| menu.name).collect();
    assert_eq!(names, [None, Some("File"), Some("Edit"), Some("View"), Some("Mailbox"), Some("Message")]);
    let laid_out: Vec<Vec<String>> = menus.iter().map(lines).collect();
    assert_eq!(laid_out[0], ["—", "Settings…"], "after About Ore");
    let file = ["New Message", "New Tab", "—", "Attach Files…", "Discard Draft", "—", "Close Tab", "—", "Print All…"];
    assert_eq!(laid_out[1], file);
    assert_eq!(laid_out[2], ["—", "Search", "Go to Field › To, Cc, Bcc, Subject"]);
    assert_eq!(menus[2].after, Some("selectAll:"), "after the system's Select All");
    assert_eq!(
        laid_out[3],
        [
            "Show Mail",
            "Show Calendar",
            "—",
            "Hide Sidebar",
            "Show Assistant",
            "—",
            "Bigger Text",
            "Smaller Text",
            "Actual Size",
            "—",
            "Next Tab",
            "Previous Tab",
        ]
    );
    assert_eq!(laid_out[4], ["Get All New Mail"]);
    assert_eq!(
        laid_out[5],
        [
            "Send",
            "Write with AI…",
            "—",
            "Reply",
            "Reply All",
            "Forward",
            "—",
            "Archive",
            "Move to Junk",
            "Move to Trash",
            "Move to Inbox",
            "Move to…",
            "Label as…",
            "Snooze…",
            "Mute",
            "—",
            "Mark as Read",
            "Mark as Unread",
            "Flag",
            "Mark as Important",
            "Mark as Not Important",
            "—",
            "Expand All",
            "Collapse All",
            "Summarize Conversation",
            "Translate Conversation",
        ]
    );
}

#[test]
fn ores_menu_checks_for_updates_where_the_copy_keeps_itself_current_then_restarts_to_one() {
    let mut app = demo();
    app.offer_updates(DemoUpdates::start);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert_eq!(lines(&bar(&rt.state)[0]), ["Check for Updates…", "—", "Settings…"], "after About Ore");

    assert!(pick(&mut rt, &woken, Does::Window(Action::Updates)));
    assert_eq!(rt.state.settings.page(), Some(Page::General), "whose row tells how the look goes");
    assert_eq!(lines(&bar(&rt.state)[0]), ["Restart to Update", "—", "Settings…"], "the demo's newer Ore is ready");
    assert!(!on(&rt, "Restart to Update"), "nothing behind Settings moves while it is open");

    rt.update(|app, _| app.settings.close());
    settle(&mut rt, &woken);
    assert!(on(&rt, "Restart to Update"));
    assert!(pick(&mut rt, &woken, Does::Window(Action::Updates)));
    assert!(!on(&rt, "Restart to Update"), "it goes in once");
    assert!(!rt.state.settings.is_open(), "restarting asks nothing more");
}

#[test]
fn an_item_is_on_only_while_it_would_do_something() {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);
    assert!(on(&rt, "New Message") && on(&rt, "Search") && on(&rt, "Settings…"));
    for title in ["Reply", "Archive", "Mark as Unread", "Expand All", "Send", "Attach Files…", "To"] {
        assert!(!on(&rt, title), "nothing chosen, no composer: {title}");
    }
    assert!(!on(&rt, "Get All New Mail"), "the demo's accounts are kept here alone");
    assert!(!on(&rt, "Close Tab"), "the last tab stays, and is as it opened");

    let (rt, _woken, _) = reading_inbox();
    assert!(on(&rt, "Reply") && on(&rt, "Archive") && on(&rt, "Mark as Unread"));
    assert!(!on(&rt, "Mark as Read"), "opened, it is read");
    assert!(on(&rt, "Close Tab"), "it takes the last tab back to every Inbox");
}

#[test]
fn where_there_are_no_tabs_the_window_is_what_closes() {
    let (mut rt, _woken, _) = reading_inbox();
    rt.update(|app, _| app.make_choice(Choice::WindowTabs(false)));
    assert!(on(&rt, "Close Window"));
}

#[test]
fn the_text_grows_and_shrinks_to_the_last_step_and_back_to_as_written() {
    let (mut rt, woken, _) = reading_inbox();
    assert!(on(&rt, "Bigger Text") && on(&rt, "Smaller Text"));
    assert!(!on(&rt, "Actual Size"), "already as written");

    let mut grown = 0;
    while pick(&mut rt, &woken, Does::Window(Action::BiggerText)) {
        grown += 1;
    }
    assert_eq!((grown, rt.state.text_scale.percent()), (5, 200), "110, 125, 150, 175, then 200");
    assert!(!on(&rt, "Bigger Text") && on(&rt, "Actual Size"));

    assert!(pick(&mut rt, &woken, Does::Window(Action::ActualSize)));
    assert!(rt.state.text_scale.is_actual());
    while pick(&mut rt, &woken, Does::Window(Action::SmallerText)) {}
    assert_eq!(rt.state.text_scale.percent(), 80);
    assert!(!on(&rt, "Smaller Text") && on(&rt, "Bigger Text"));
}

#[test]
fn while_something_asks_or_settings_is_open_only_the_sidebar_is_on() {
    let (mut rt, woken, _) = reading_inbox();
    let only_the_sidebar = |rt: &Runtime<App>| on_now(rt) == ["Hide Sidebar"];
    rt.update(|app, _| app.settings.open());
    settle(&mut rt, &woken);
    assert!(only_the_sidebar(&rt), "Settings is open");

    rt.update(|app, _| app.settings.close());
    rt.update(|app, _| assert!(reader::ask(app, reader::Command::MoveTo)));
    settle(&mut rt, &woken);
    assert!(only_the_sidebar(&rt), "the Move to… menu asks where");
}

#[test]
fn while_the_calendar_shows_the_bar_offers_its_views_pages_events_and_hours() {
    let (rt, _woken) = calendar_showing();
    let menus = bar(&rt.state);
    let names: Vec<Option<&str>> = menus.iter().map(|menu| menu.name).collect();
    let calendar = [None, Some("File"), Some("Edit"), Some("View"), Some("Calendar"), Some("Event"), Some("Message")];
    assert_eq!(names, calendar);
    let laid_out: Vec<Vec<String>> = menus.iter().map(lines).collect();
    let file = [
        "New Event",
        "Quick Event",
        "New Message",
        "New Tab",
        "—",
        "Save Event",
        "—",
        "Attach Files…",
        "Discard Draft",
        "—",
        "Close Tab",
    ];
    assert_eq!(laid_out[1], file);
    let key = |title: &str| items(&menus).into_iter().find(|offer| offer.title == title).unwrap().keys.menu_key();
    assert_eq!(key("New Event"), "mod+n".parse().ok());
    assert_eq!(key("Quick Event"), "mod+alt+n".parse().ok());
    assert_eq!(key("New Message"), None, "its keys are New Event's while the calendar shows");
    assert_eq!(
        laid_out[3],
        [
            "Show Mail",
            "Show Calendar",
            "—",
            "Day",
            "Week",
            "Month",
            "Year",
            "Schedule",
            "—",
            "Hide Sidebar",
            "—",
            "Zoom In",
            "Zoom Out",
            "Actual Size",
            "—",
            "Next Tab",
            "Previous Tab",
        ]
    );
    assert_eq!(
        laid_out[4],
        ["Go to Today", "Go to Date…", "—", "Previous Week", "Next Week", "—", "Refresh Calendars"]
    );
    assert_eq!(
        laid_out[5],
        [
            "Open Event",
            "Edit Event",
            "Duplicate Event",
            "Join Video Call",
            "Email Guests…",
            "—",
            "Copy Event",
            "Cut Event",
            "Paste Event",
            "—",
            "Accept",
            "Maybe",
            "Decline",
            "—",
            "Move 15 Minutes Earlier",
            "Move 15 Minutes Later",
            "Move to the Day Before",
            "Move to the Day After",
            "—",
            "Delete Event"
        ]
    );
    assert_eq!(
        laid_out[6],
        ["Send", "Write with AI…"],
        "for a composer docked over the calendar, and nothing of the reader's"
    );

    for title in ["Show Mail", "Day", "Go to Today", "Go to Date…", "Zoom In"] {
        assert!(on(&rt, title), "{title}");
    }
    for title in ["Show Calendar", "Week", "Actual Size", "Refresh Calendars"] {
        assert!(!on(&rt, title), "{title} would do nothing: no calendar service to ask");
    }
    for title in
        ["Save Event", "Open Event", "Edit Event", "Duplicate Event", "Join Video Call", "Accept", "Delete Event"]
    {
        assert!(!on(&rt, title), "{title} would do nothing: no event is picked");
    }
}

#[test]
fn picking_a_calendar_item_does_what_its_key_does() {
    let (mut rt, woken) = calendar_showing();
    let anchor = |rt: &Runtime<App>| rt.state.calendar.half.browsing().anchor();
    let today = anchor(&rt);
    assert!(pick(&mut rt, &woken, Does::Calendar(Calendar::Next)));
    assert_eq!(anchor(&rt), today.checked_add(1.week()).unwrap());
    assert!(pick(&mut rt, &woken, Does::Calendar(Calendar::Today)));
    assert_eq!(anchor(&rt), today);

    assert!(pick(&mut rt, &woken, Does::Calendar(Calendar::Show(Kind::Month))));
    assert!(on(&rt, "Next Month") && !on(&rt, "Zoom In"), "a month has no hours to make taller");

    assert!(pick(&mut rt, &woken, Does::Calendar(Calendar::GoToDate)));
    assert_eq!(on_now(&rt), ["Hide Sidebar"], "Go to Date… asks which day");
    press(&mut rt, Key::Escape, Mods::default());
    settle(&mut rt, &woken);
    assert!(on(&rt, "Show Mail"));

    assert!(pick(&mut rt, &woken, Does::Window(Action::ShowMail)));
    assert_eq!(rt.state.half(), Half::Mail);
}

#[test]
fn an_item_reads_as_what_it_would_do() {
    let (mut rt, woken, open) = reading_inbox();
    assert!(pick(&mut rt, &woken, Does::Reader(Act::Run(reader::Command::ToggleFlag))));
    assert!(rt.state.store.message(open).unwrap().is_flagged());
    assert!(on(&rt, "Unflag"));

    assert!(pick(&mut rt, &woken, Does::Window(Action::Sidebar)));
    assert!(on(&rt, "Show Sidebar"), "hidden, the sidebar is shown by it");
}

#[test]
fn picking_an_item_does_what_its_key_does() {
    let (mut rt, woken, open) = reading_inbox();
    assert!(pick(&mut rt, &woken, Does::Reader(Act::Run(reader::Command::Archive))));
    assert!(rt.state.store.message(open).unwrap().is_filed_in(fixture::PERSONAL_ARCHIVE));
    assert!(pick(&mut rt, &woken, Does::Reader(Act::Answer(ore_core::Answer::Reply))));
    assert!(rt.find("composer-1-inline").is_some(), "a reply to the message open now, under it");

    assert!(pick(&mut rt, &woken, Does::Window(Action::NewMessage)));
    assert!(rt.find("composer-2-panel").is_some());
    assert!(on(&rt, "Attach Files…") && on(&rt, "Subject"));
    assert!(pick(&mut rt, &woken, Does::Composer(composer::Command::GoTo(Field::Subject))));
    assert!(pick(&mut rt, &woken, Does::Composer(composer::Command::Discard)));
    assert!(rt.find("composer-2-panel").is_none(), "an empty draft goes without asking");

    assert!(pick(&mut rt, &woken, Does::Window(Action::Settings)));
    assert!(rt.state.settings.is_open());
}

#[test]
fn every_item_has_an_id_of_its_own_and_shows_keys_settings_lists() {
    let (mut rt, woken, _) = reading_inbox();
    pick(&mut rt, &woken, Does::Window(Action::NewMessage));
    let items = items(&bar(&rt.state));
    let ids: HashSet<String> = items.iter().map(|offer| id(offer.command)).collect();
    assert_eq!(ids.len(), items.len(), "the system finds each item by its id");
    assert!(items.iter().all(|offer| !offer.title.trim().is_empty()));

    let listed: Vec<Keys> =
        shortcuts(&rt.state).iter().flat_map(|group| group.shortcuts.iter().map(|shortcut| shortcut.keys)).collect();
    for offer in items.iter().filter(|offer| offer.keys != Keys::chords(&[])) {
        assert!(listed.contains(&offer.keys), "{} shows keys Settings doesn't list", offer.title);
    }
    let shown: Vec<String> =
        items.iter().filter_map(|offer| offer.keys.menu_key()).map(|key| key.to_string()).collect();
    assert_eq!(shown.iter().collect::<HashSet<_>>().len(), shown.len(), "a key is one item's: {shown:?}");
}

/// Ore on the demo with its demo account, whose calendars come in from its calendar service, the
/// calendar showing the week of the account's design review with the review picked.
fn review_picked() -> (Runtime<App>, mpsc::Receiver<()>) {
    let mut app = demo();
    app.add_demo_account();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    rt.update(|app, _| {
        let owner = app.store.accounts().last().expect("the demo account").clone();
        let own = app.calendars.calendar_named(owner.id, &owner.email).expect("its own calendar is listed").id;
        let review = EventId { calendar: own, event: "review".to_owned(), instance: None };
        let occurrence = app.calendars.occurrence(&review).expect("the review is read");
        let zone = format::zone();
        let day = occurrence.time.window(&zone).start.to_zoned(zone).date();
        app.show_half(Half::Calendar);
        let browsing = app.calendar.half.browsing_mut();
        browsing.go_to(day);
        browsing.pick(Some(review));
    });
    settle(&mut rt, &woken);
    (rt, woken)
}

#[test]
fn open_event_shows_the_picked_events_details_and_email_guests_writes_to_them_from_its_account() {
    let (mut rt, woken) = review_picked();
    assert!(on(&rt, "Open Event"));
    assert!(pick(&mut rt, &woken, Does::Calendar(Calendar::OpenEvent)));
    assert!(rt.find("calendar-details").is_some());
    assert!(!on(&rt, "Open Event"), "its details show already");

    rt.click("calendar-details-email");
    settle(&mut rt, &woken);
    assert!(rt.find("calendar-details").is_none(), "the details make way for the message");
    assert!(rt.find("composer-1-page").is_some());
    let to = words_in(&rt, "composer-1-to");
    // Each guest a chip, shown by name.
    for guest in ["Ploy Srisuk", "Mika Lindqvist", "Anan Thongdee"] {
        assert!(to.contains(guest), "{guest} in {to:?}");
    }
    assert!(!to.contains("demo.example"), "not the account itself: {to:?}");
    assert_eq!(words_in(&rt, "composer-1-subject"), "Design review: Calendar");
    let from = words_in(&rt, "composer-1-from-trigger");
    assert!(from.contains("nok@demo.example"), "from the account whose calendar it is on: {from:?}");
}

#[test]
fn delete_event_asks_whether_to_tell_the_guests_says_so_and_undo_brings_the_review_back() {
    let (mut rt, woken) = review_picked();
    let review = rt.state.calendar.half.browsing().picked().cloned().expect("the review picked");
    assert!(on(&rt, "Delete Event") && on(&rt, "Join Video Call") && on(&rt, "Email Guests…"));
    assert!(pick(&mut rt, &woken, Does::Calendar(Calendar::Delete)));
    assert!(rt.find("calendar-asking-notify-dialog").is_some(), "the account called it: its guests are asked about");
    rt.click("calendar-asking-dont-send");
    settle(&mut rt, &woken);
    assert!(rt.state.calendars.event(&review).is_none());
    assert!(rt.state.calendar.half.browsing().picked().is_none(), "nothing is left picked");
    let [(id, what)] = &told(&rt)[..] else { panic!("one notice: {:?}", told(&rt)) };
    assert_eq!(what, "Event deleted");

    rt.click(&format!("notice-{id}-undo"));
    settle(&mut rt, &woken);
    assert!(rt.state.calendars.event(&review).is_some(), "back, its guests never told");
    assert!(told(&rt).is_empty());
}

/// The words drawn inside the element keyed `key`, run together.
fn words_in(rt: &Runtime<App>, key: &str) -> String {
    let elements = rt.elements();
    let Some(field) = elements.iter().find(|element| element.key.as_deref() == Some(key)) else { return String::new() };
    let inside = elements.iter().filter(|element| element.path.starts_with(&field.path));
    inside.filter_map(|element| element.text.as_deref()).collect()
}
