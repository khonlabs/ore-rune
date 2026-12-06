use std::collections::HashSet;
use std::sync::mpsc;

use ore_core::{MessageId, Scope, fixture};
use ore_feature_composer::{self as composer, Field};
use ore_feature_reader::{self as reader, Act};
use ore_ui::keys::Keys;
use rune::Runtime;

use super::*;
use crate::shell::shortcuts;
use crate::testing::{demo, reading, settle, window};

/// Ore with the first message of the personal Inbox open, and read.
fn reading_inbox() -> (Runtime<App>, mpsc::Receiver<()>, MessageId) {
    let (app, open) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken, open)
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
    assert_eq!(laid_out[1], ["New Message", "—", "Attach Files…", "Discard Draft"]);
    assert_eq!(laid_out[2], ["—", "Search", "Go to Field › To, Cc, Bcc, Subject"]);
    assert_eq!(menus[2].after, Some("selectAll:"), "after the system's Select All");
    assert_eq!(laid_out[3], ["Hide Sidebar", "—", "Bigger Text", "Smaller Text", "Actual Size"]);
    assert_eq!(laid_out[4], ["Get All New Mail"]);
    assert_eq!(
        laid_out[5],
        [
            "Send",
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
            "—",
            "Mark as Read",
            "Mark as Unread",
            "Flag",
            "—",
            "Expand All",
            "Collapse All",
        ]
    );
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

    let (rt, _woken, _) = reading_inbox();
    assert!(on(&rt, "Reply") && on(&rt, "Archive") && on(&rt, "Mark as Unread"));
    assert!(!on(&rt, "Mark as Read"), "opened, it is read");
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
    let only_the_sidebar = |rt: &Runtime<App>| {
        items(&bar(&rt.state)).iter().filter(|offer| offer.enabled).map(|offer| offer.title).collect::<Vec<_>>()
            == ["Hide Sidebar"]
    };
    rt.update(|app, _| app.settings.open());
    settle(&mut rt, &woken);
    assert!(only_the_sidebar(&rt), "Settings is open");

    rt.update(|app, _| app.settings.close());
    rt.update(|app, _| assert!(reader::ask(app, reader::Command::MoveTo)));
    settle(&mut rt, &woken);
    assert!(only_the_sidebar(&rt), "the Move to… menu asks where");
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
    assert!(rt.find("composer-1-panel").is_some(), "a reply to the message open now");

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
        shortcuts().iter().flat_map(|group| group.shortcuts.iter().map(|shortcut| shortcut.keys)).collect();
    for offer in items.iter().filter(|offer| offer.keys != Keys::chords(&[])) {
        assert!(listed.contains(&offer.keys), "{} shows keys Settings doesn't list", offer.title);
    }
    let shown: Vec<String> =
        items.iter().filter_map(|offer| offer.keys.menu_key()).map(|key| key.to_string()).collect();
    assert_eq!(shown.iter().collect::<HashSet<_>>().len(), shown.len(), "a key is one item's: {shown:?}");
}
