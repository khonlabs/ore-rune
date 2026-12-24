use std::collections::HashSet;
use std::sync::mpsc;

use ore_core::{Action as Filed, MailIntent, MailboxId, MessageId, Scope, fixture};
use ore_feature_calendar::Kind;
use ore_feature_settings::{Choice, Page};
use ore_feature_workspace::Shows;
use ore_ui::keys::{Keys, Shortcut};
use rune::{Chord, Key, KeyEvent, KeyPlatform, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use rune_kit::shell;

use super::{ASSISTANT, Action, calendar, shortcuts, tables};
use crate::app::{App, Half};
use crate::testing::{click, command, press, reading, rows, settle, shift_command, texts, type_key, typing, window};

/// Ore with the first message of the personal Inbox open.
fn reading_inbox() -> (Runtime<App>, mpsc::Receiver<()>, MessageId) {
    let (app, open) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken, open)
}

fn filed_in(rt: &Runtime<App>, message: MessageId, mailbox: MailboxId) -> bool {
    rt.state.store.message(message).is_some_and(|m| m.is_filed_in(mailbox))
}

/// The modifiers of the halves' keys: ⌃⌘ on a Mac, Alt elsewhere.
fn halves() -> Mods {
    match KeyPlatform::current() {
        KeyPlatform::Mac => Mods { ctrl: true, ..command() },
        _ => Mods { alt: true, ..Mods::default() },
    }
}

/// Asserts that among `keys`, every key a half reads, a single key (after its lead, if any) or a
/// chord does one thing, and a key that leads others does nothing on its own.
fn one_thing_each(keys: &[Keys], half: &str) {
    let singles: Vec<(Option<char>, char)> =
        keys.iter().filter_map(|keys| keys.single.map(|single| (keys.lead, single))).collect();
    let distinct = singles.iter().collect::<HashSet<_>>().len();
    assert_eq!(distinct, singles.len(), "in {half} a single key does one thing: {singles:?}");
    for lead in keys.iter().filter_map(|keys| keys.lead) {
        assert!(!singles.contains(&(None, lead)), "in {half} {lead} leads others, so it does nothing alone");
    }
    let chords: Vec<Chord> = keys.iter().flat_map(|keys| keys.chords.iter().copied()).collect();
    for (i, chord) in chords.iter().enumerate() {
        let again = chords[i + 1..].iter().any(|other| chord.same_keys(other, KeyPlatform::current()));
        assert!(!again, "in {half} {chord} does one thing");
    }
}

/// Presses the key at `code` on a layout where it types `typed`, and `base` with no modifiers.
fn press_on_layout(rt: &mut Runtime<App>, code: PhysicalKeyCode, typed: &str, base: char, shift: bool) {
    let mods = Mods { shift, ..Mods::default() };
    let physical = PhysicalInput::Key {
        key: code,
        mods,
        pressed: true,
        repeat: false,
        text: Some(typed.to_owned()),
        consumed_mods: Mods { shift, ..Mods::default() },
    };
    rt.physical_key_input(physical, KeyEvent { key: Key::Text(typed.to_owned()), mods }, Some(base));
    rt.frame(1.0 / 60.0);
}

#[test]
fn single_keys_file_and_mark_the_open_message_and_command_z_takes_it_back() {
    let (mut rt, _woken, open) = reading_inbox();
    let message = |rt: &Runtime<App>| rt.state.store.message(open).unwrap().clone();
    type_key(&mut rt, 's');
    assert!(message(&rt).is_flagged());
    type_key(&mut rt, 'U');
    assert!(!message(&rt).is_read());
    type_key(&mut rt, 'I');
    assert!(message(&rt).is_read());

    type_key(&mut rt, 'e');
    assert!(filed_in(&rt, open, fixture::PERSONAL_ARCHIVE));
    assert_ne!(rt.state.selection.open(), Some(open), "the next message opens");
    press(&mut rt, Key::Command('z'), command());
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX));
    assert_eq!(rt.state.selection.open(), Some(open), "and it opens again where it was");
}

#[test]
fn with_single_keys_turned_off_letters_do_nothing_and_the_list_keys_still_work() {
    let (mut rt, _woken, open) = reading_inbox();
    rt.update(|app, _| app.make_choice(Choice::SingleKeys(false)));
    type_key(&mut rt, 'e');
    type_key(&mut rt, 's');
    type_key(&mut rt, 'j');
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX));
    assert!(!rt.state.store.message(open).unwrap().is_flagged());
    assert_eq!(rt.state.selection.open(), Some(open), "j moves nothing");

    press(&mut rt, Key::Down, Mods::default());
    assert_ne!(rt.state.selection.open(), Some(open), "↓ still does");
    press(&mut rt, Key::Up, Mods::default());
    press(&mut rt, Key::Backspace, Mods::default());
    assert!(filed_in(&rt, open, fixture::PERSONAL_TRASH), "so does ⌫");
    press(&mut rt, Key::Command('z'), command());
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX), "and ⌘Z");
}

#[test]
fn command_comma_opens_settings_and_nothing_behind_it_moves_while_it_is_open() {
    let (mut rt, _woken, open) = reading_inbox();
    press(&mut rt, Key::Command(','), command());
    assert!(rt.state.settings.is_open());
    assert!(rt.find("settings-appearance").is_some());
    type_key(&mut rt, 'e');
    press(&mut rt, Key::Down, Mods::default());
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX));
    assert_eq!(rt.state.selection.open(), Some(open));

    press(&mut rt, Key::Escape, Mods::default());
    assert!(!rt.state.settings.is_open());
    type_key(&mut rt, 'e');
    assert!(filed_in(&rt, open, fixture::PERSONAL_ARCHIVE), "closed, the keys are the list's again");
}

#[test]
fn on_a_thai_keyboard_the_keys_are_where_a_us_one_has_them() {
    let (mut rt, _woken, open) = reading_inbox();
    // Shift-1 types "+" there, and is still the key of "!".
    press_on_layout(&mut rt, PhysicalKeyCode::Digit1, "+", 'ๅ', true);
    assert!(filed_in(&rt, open, fixture::PERSONAL_JUNK));
    rt.update(|app, _| app.open_scope(Scope::Mailbox(fixture::PERSONAL_JUNK)));
    rt.update(|app, _| app.open_message(open));
    // The E key types "ำ".
    press_on_layout(&mut rt, PhysicalKeyCode::KeyE, "ำ", 'ำ', false);
    assert!(filed_in(&rt, open, fixture::PERSONAL_ARCHIVE));
}

#[test]
fn backspace_moves_to_trash_and_there_asks_before_deleting_for_good() {
    let (mut rt, woken, open) = reading_inbox();
    press(&mut rt, Key::Backspace, Mods::default());
    assert!(filed_in(&rt, open, fixture::PERSONAL_TRASH));
    click(&mut rt, &woken, &format!("mailbox-{}", fixture::PERSONAL_TRASH.0));
    click(&mut rt, &woken, &format!("message-{}", open.0));

    press(&mut rt, Key::Backspace, Mods::default());
    assert!(rt.find("reader-delete-dialog").is_some());
    // Nothing behind the question moves while it waits.
    type_key(&mut rt, 'i');
    press(&mut rt, Key::Down, Mods::default());
    assert!(filed_in(&rt, open, fixture::PERSONAL_TRASH));
    assert_eq!(rt.state.selection.open(), Some(open));
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.find("reader-delete-dialog").is_none());
    assert!(filed_in(&rt, open, fixture::PERSONAL_TRASH), "Escape keeps it");

    press(&mut rt, Key::Delete, Mods::default());
    click(&mut rt, &woken, "reader-delete-confirm");
    assert!(rt.state.store.message(open).is_none());
    assert_ne!(rt.state.selection.open(), Some(open));
}

#[test]
fn the_keys_work_again_once_the_message_a_question_was_about_is_gone() {
    let (mut rt, woken, open) = reading_inbox();
    press(&mut rt, Key::Backspace, Mods::default());
    click(&mut rt, &woken, &format!("mailbox-{}", fixture::PERSONAL_TRASH.0));
    click(&mut rt, &woken, &format!("message-{}", open.0));
    press(&mut rt, Key::Backspace, Mods::default());
    assert!(rt.find("reader-delete-dialog").is_some());

    // Deleted for good on the person's phone, meanwhile.
    rt.update(|app, _| {
        let deleted = MailIntent::new(Filed::DeleteForever, [open]);
        app.store.apply(&deleted, fixture::DAY0).unwrap();
    });
    settle(&mut rt, &woken);
    assert!(rt.state.store.message(open).is_none());
    assert!(rt.find("reader-delete-dialog").is_none());
    press(&mut rt, Key::Text("n".to_owned()), command());
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_some(), "New Message by its keys");
}

#[test]
fn v_opens_move_to_and_nothing_behind_it_moves_while_it_is_open() {
    let (mut rt, woken, open) = reading_inbox();
    type_key(&mut rt, 'v');
    let receipts = format!("move-to-{}", fixture::RECEIPTS.0);
    assert!(rt.find(&receipts).is_some());
    press(&mut rt, Key::Down, Mods::default());
    press(&mut rt, Key::Backspace, Mods::default());
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX));
    assert_eq!(rt.state.selection.open(), Some(open));
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.find(&receipts).is_none());

    type_key(&mut rt, 'v');
    click(&mut rt, &woken, &receipts);
    assert!(filed_in(&rt, open, fixture::RECEIPTS));
}

#[test]
fn slash_goes_to_search_where_keys_are_words() {
    let (mut rt, woken, open) = reading_inbox();
    type_key(&mut rt, '/');
    assert!(typing(&mut rt));
    press(&mut rt, Key::Text("e".to_owned()), Mods::default());
    settle(&mut rt, &woken);
    assert!(texts(&rt).iter().any(|t| t == "e"), "the slash isn't typed, the e is");
    press(&mut rt, Key::Backspace, Mods::default());
    settle(&mut rt, &woken);
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX), "neither archives nor trashes");
}

#[test]
fn a_clicked_button_leaves_the_keys_to_the_window_even_once_it_is_gone() {
    let (app, open) = reading(Scope::Mailbox(fixture::WORK_SPAM));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert_eq!(rows(&rt.state), [open], "the only message there");
    click(&mut rt, &woken, "reader-trash");
    assert_eq!(rt.state.selection.open(), None);
    assert!(rt.find("reader-trash").is_none(), "the button went with the message");
    assert!(!typing(&mut rt), "the search field didn't take the keys");
    press(&mut rt, Key::Command('z'), command());
    assert!(filed_in(&rt, open, fixture::WORK_SPAM));
}

#[test]
fn semicolon_opens_up_the_conversation_and_the_next_message_starts_as_its_own_does() {
    let (app, open) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let earlier = rt.state.store.conversation(open)[0];
    let turn = format!("reader-message-{}-turn", earlier.0);
    let opened_up = |rt: &Runtime<App>| {
        rt.elements().into_iter().find(|element| element.key.as_deref() == Some(turn.as_str())).and_then(|e| e.expanded)
    };
    assert_eq!(opened_up(&rt), Some(false));
    type_key(&mut rt, ';');
    assert_eq!(opened_up(&rt), Some(true));

    // To the next message and back: the conversation shows again as it starts.
    press(&mut rt, Key::Down, Mods::default());
    press(&mut rt, Key::Up, Mods::default());
    assert_eq!(rt.state.selection.open(), Some(open));
    assert_eq!(opened_up(&rt), Some(false));
}

#[test]
fn shift_arrows_choose_several_and_single_keys_act_on_them_all() {
    let (mut rt, woken, open) = reading_inbox();
    let ids = rows(&rt.state);
    assert!(ids.len() > 2 && ids[0] == open);
    let shift = Mods { shift: true, ..Mods::default() };
    press(&mut rt, Key::Down, shift);
    assert_eq!(rt.state.selection.len(), 2);
    assert!(rt.find("reader-several").is_some(), "the reader shows them together");
    let archived = ore_feature_message_list::stood_for(&rt.state, ids[..2].iter().copied());
    assert!(archived.len() >= 2, "what the list shows of the conversations the rows stand for");

    type_key(&mut rt, 'e');
    settle(&mut rt, &woken);
    assert!(archived.iter().all(|id| filed_in(&rt, *id, fixture::PERSONAL_ARCHIVE)));
    assert_eq!(rt.state.selection.closed(), Some(ids[2]), "the place is at the row below them, which isn't opened");
    // The notice counts the two conversations, however many messages they held.
    let said = "Archived 2 conversations".to_owned();
    assert!(texts(&rt).contains(&said), "{:?}", texts(&rt));

    press(&mut rt, Key::Up, Mods::default());
    assert_eq!(rt.state.selection.open(), rows(&rt.state).first().copied(), "a plain arrow chooses one");
}

#[test]
fn escape_closes_the_open_message_and_the_arrows_go_on_from_where_it_was() {
    let (mut rt, _woken, open) = reading_inbox();
    let ids = rows(&rt.state);
    assert!(ids.len() > 2 && ids[0] == open);
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.selection.is_empty(), "nothing open");
    assert_eq!(rt.state.selection.closed(), Some(open), "its place kept");
    assert!(rt.find("reader-trash").is_none(), "the reader went with it");
    type_key(&mut rt, 'e');
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX), "nothing chosen for the reader's keys to file");

    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(rt.state.selection.open(), Some(ids[1]), "the row below it opens");

    // Several chosen: Escape lets go of them all, keeping the end ⇧ drew to.
    press(&mut rt, Key::Down, Mods { shift: true, ..Mods::default() });
    assert_eq!(rt.state.selection.len(), 2);
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(rt.state.selection.closed(), Some(ids[2]));
    press(&mut rt, Key::Up, Mods::default());
    assert_eq!(rt.state.selection.open(), Some(ids[1]), "the row above the end of the run");
}

#[test]
fn escape_is_the_search_fields_until_it_has_left_it() {
    let (mut rt, woken, open) = reading_inbox();
    type_key(&mut rt, '/');
    press(&mut rt, Key::Text("lunch".to_owned()), Mods::default());
    settle(&mut rt, &woken);
    press(&mut rt, Key::Escape, Mods::default());
    settle(&mut rt, &woken);
    assert!(typing(&mut rt), "emptied, the field keeps the keyboard");
    assert!(!texts(&rt).iter().any(|text| text == "lunch"));
    assert_eq!(rt.state.selection.open(), Some(open), "the list as it was before the search");

    press(&mut rt, Key::Escape, Mods::default());
    assert!(!typing(&mut rt), "empty, the field lets go of the keyboard");
    assert_eq!(rt.state.selection.open(), Some(open), "and the message stays open");
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(rt.state.selection.closed(), Some(open), "then the window's: it closes");
}

#[test]
fn escape_during_a_drag_of_the_divider_puts_it_back_and_the_message_stays_open() {
    let (mut rt, _woken, open) = reading_inbox();
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let list_share = |rt: &Runtime<App>| {
        let tab = rt.state.workspace.tab();
        tab.panes().find(|pane| pane.shows == Shows::List).expect("the list").share
    };
    let share = list_share(&rt);
    let [x, y, w, h] = rt.presented("panes-divider-0").expect("the divider beside the open message").0;
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    for step in 1..=4 {
        rt.pointer_move(x + 30.0 * step as f32, y);
        rt.frame(1.0 / 60.0);
    }
    assert_ne!(list_share(&rt), share, "it follows the pointer");

    press(&mut rt, Key::Escape, Mods::default());
    rt.pointer_up(x + 120.0, y);
    rt.frame(1.0 / 60.0);
    assert!((list_share(&rt) - share).abs() < 0.001, "put back");
    assert_eq!(rt.state.selection.open(), Some(open), "the drag took the Escape");
}

#[test]
fn command_a_chooses_every_row_unless_typing_takes_it() {
    let (mut rt, woken, _) = reading_inbox();
    press(&mut rt, Key::Command('a'), command());
    assert_eq!(rt.state.selection.len(), rows(&rt.state).len());

    type_key(&mut rt, '/');
    press(&mut rt, Key::Text("lunch".to_owned()), Mods::default());
    settle(&mut rt, &woken);
    let chosen = rt.state.selection.clone();
    press(&mut rt, Key::Command('a'), command());
    assert_eq!(rt.state.selection, chosen, "in the search field it selects what was typed");
}

#[test]
fn c_writes_a_new_message_and_once_single_keys_are_off_only_command_n_does() {
    let (mut rt, woken, _) = reading_inbox();
    type_key(&mut rt, 'c');
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_some());
    type_key(&mut rt, 'c');
    settle(&mut rt, &woken);
    assert!(rt.find("composer-2-page").is_none(), "in To, c is typed");

    let (mut rt, woken, _) = reading_inbox();
    rt.update(|app, _| app.make_choice(Choice::SingleKeys(false)));
    type_key(&mut rt, 'c');
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_none());
    press(&mut rt, Key::Command('n'), command());
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_some());
}

#[test]
fn command_plus_and_minus_set_what_messages_say_larger_and_smaller_and_command_zero_as_written() {
    let (mut rt, _woken, _) = reading_inbox();
    let percent = |rt: &Runtime<App>| rt.state.text_scale.percent();
    press(&mut rt, Key::Command('='), command());
    assert_eq!(percent(&rt), 110, "⌘= is ⌘+ without the Shift a US keyboard types + with");
    press(&mut rt, Key::Command('+'), shift_command());
    assert_eq!(percent(&rt), 125);
    for _ in 0..3 {
        press(&mut rt, Key::Command('-'), command());
    }
    assert_eq!(percent(&rt), 90);

    // From the search field too, as from the menu bar: what is typed there isn't set larger,
    // but the message beside it is.
    type_key(&mut rt, '/');
    assert!(typing(&mut rt));
    press(&mut rt, Key::Command('0'), command());
    assert_eq!(percent(&rt), 100);
    assert!(typing(&mut rt), "the search field keeps the keyboard");
}

#[test]
fn without_tabs_their_keys_do_nothing_and_settings_lists_none_for_them() {
    let (mut rt, _, _) = reading_inbox();
    rt.update(|s, _| s.make_choice(Choice::WindowTabs(false)));
    assert!(shortcuts(&rt.state).iter().all(|group| group.title != "Tabs"));
    press(&mut rt, Key::Command('t'), command());
    assert_eq!(rt.state.workspace.tabs().len(), 1, "⌘T opens none");
}

#[test]
fn settings_lists_every_key_once_in_the_order_ore_reads_them() {
    let (rt, _, _) = reading_inbox();
    let groups = shortcuts(&rt.state);
    let titles: Vec<&str> = groups.iter().map(|group| group.title).collect();
    let mail = ["Mail", "Message List", "Go To", "Tabs", "Messages", "Answering", "Conversation", "View", "Writing"];
    assert_eq!(
        titles,
        [
            "Mail",
            "Message List",
            "Go To",
            "Tabs",
            "Messages",
            "Answering",
            "Conversation",
            "Calendar",
            "View",
            "Writing"
        ]
    );
    let listed: Vec<Shortcut> = groups.iter().flat_map(|group| group.shortcuts.iter().copied()).collect();
    let keys_of = |titles: &[&str]| -> Vec<Keys> {
        let groups = groups.iter().filter(|group| titles.contains(&group.title));
        groups.flat_map(|group| group.shortcuts.iter().map(|shortcut| shortcut.keys)).collect()
    };

    // A key means one thing in each half: in the mail every key but the calendar's; in the
    // calendar its own, the window's that work there but those it takes (New Message's are New
    // Event's) and the composer's. The assistant has one key wherever it helps: Write with AI…'s
    // while a message is being written, the assistant's beside the mail otherwise.
    let key_of = |does: &str| listed.iter().find(|shortcut| shortcut.does == does).unwrap().keys;
    assert_eq!(key_of("Show or Hide Assistant"), key_of("Write with AI…"));
    assert_eq!(key_of("Get All New Mail"), key_of("Refresh Calendars"), "one key brings either half up to date");
    one_thing_each(&keys_of(&mail[..mail.len() - 1]), "the mail");
    let mut written = keys_of(&mail);
    written.retain(|keys| *keys != ASSISTANT);
    one_thing_each(&written, "the mail, while a message is being written");
    let mut calendar = keys_of(&["Calendar", "Writing"]);
    let works_there = || tables().filter(|(action, _)| action.works_in(Half::Calendar));
    let taken: Vec<Action> =
        works_there().filter(|(_, keys)| calendar::keys::takes(keys)).map(|&(action, _)| action).collect();
    assert_eq!(taken, [Action::NewMessage]);
    calendar.extend(works_there().filter(|(_, keys)| !calendar::keys::takes(keys)).map(|&(_, keys)| keys));
    one_thing_each(&calendar, "the calendar");

    // The sidebar's key is read by rune-kit: the one listed is one it reads.
    let sidebar = listed.iter().find(|shortcut| shortcut.does == "Show or Hide Sidebar").unwrap();
    let toggle = KeyEvent { key: Key::Command('b'), mods: shift_command() };
    assert!(sidebar.keys.chords[0].matches(&toggle) && shell::is_sidebar_toggle(&toggle));
}

#[test]
fn the_halves_keys_show_the_calendar_and_the_mail() {
    let (mut rt, woken, open) = reading_inbox();
    press(&mut rt, Key::Text("2".to_owned()), halves());
    settle(&mut rt, &woken);
    assert_eq!(rt.state.half(), Half::Calendar);
    press(&mut rt, Key::Text("1".to_owned()), halves());
    settle(&mut rt, &woken);
    assert_eq!((rt.state.half(), rt.state.selection.open()), (Half::Mail, Some(open)), "as it was left");
}

#[test]
fn while_the_calendar_shows_its_keys_come_first_and_the_mails_do_nothing() {
    let (mut rt, woken, open) = reading_inbox();
    rt.update(|app, _| app.show_half(Half::Calendar));
    settle(&mut rt, &woken);
    let kind = |rt: &Runtime<App>| rt.state.calendar.half.browsing().kind();
    let anchor = |rt: &Runtime<App>| rt.state.calendar.half.browsing().anchor();
    type_key(&mut rt, 'm');
    assert_eq!(kind(&rt), Kind::Month);
    press(&mut rt, Key::Command('1'), command());
    assert_eq!(kind(&rt), Kind::Day);
    let today = anchor(&rt);
    type_key(&mut rt, 'j');
    assert_eq!(anchor(&rt), today.tomorrow().unwrap(), "j is the next page here, not the next message");
    type_key(&mut rt, 't');
    assert_eq!(anchor(&rt), today);

    // ⌘+ makes the hours taller, never the hidden mail's text larger.
    press(&mut rt, Key::Command('='), command());
    assert!(!rt.state.calendar.choices.hour_height.is_actual_size());
    assert!(rt.state.text_scale.is_actual());

    // The reader's keys and the list's are the mail's.
    type_key(&mut rt, 'e');
    press(&mut rt, Key::Down, Mods::default());
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX));
    assert_eq!(rt.state.workspace.tabs()[0].left().selection.open(), Some(open), "open yet, in the mail's tab");

    // ⌘F searches what shows.
    press(&mut rt, Key::Command('f'), command());
    assert!(typing(&mut rt));
    assert_eq!(rt.state.half(), Half::Calendar);

    // The field keeps the keys held without ⌘, ⌃ or ⌥: the arrows move its caret.
    let before = anchor(&rt);
    for key in [Key::Left, Key::Right, Key::Down, Key::Enter] {
        press(&mut rt, key, Mods::default());
    }
    assert_eq!(anchor(&rt), before, "← and → step no page while typing");
}

#[test]
fn command_f_shows_the_hidden_sidebar_whose_head_holds_the_calendars_search() {
    let (mut rt, woken, _) = reading_inbox();
    rt.update(|app, _| {
        app.show_half(Half::Calendar);
        app.sidebar.set_open(false);
    });
    settle(&mut rt, &woken);
    assert!(!rt.state.sidebar.is_open());

    press(&mut rt, Key::Command('f'), command());
    settle(&mut rt, &woken);
    assert!(rt.state.sidebar.is_open(), "the sidebar shows, the field at its head");
    assert!(typing(&mut rt), "the person is in the field");
    press(&mut rt, Key::Text("lunch".to_owned()), Mods::default());
    settle(&mut rt, &woken);
    assert!(rt.state.calendar.half.is_searching());
}

#[test]
fn with_no_event_for_it_to_pick_in_the_calendar_tab_moves_through_the_window() {
    let (mut rt, woken, _) = reading_inbox();
    rt.update(|app, _| app.show_half(Half::Calendar));
    settle(&mut rt, &woken);
    let focused = |rt: &Runtime<App>| rt.elements().into_iter().any(|element| element.focused);
    assert!(!focused(&rt));
    press(&mut rt, Key::Tab, Mods::default());
    assert_eq!(rt.state.calendar.half.browsing().picked(), None, "no calendar, no event");
    assert!(focused(&rt), "the first of the window's controls");
}

#[test]
fn the_shortcuts_page_lists_the_keys_of_the_window_the_reader_the_calendar_and_the_composer() {
    let (mut rt, woken, _) = reading_inbox();
    rt.update(|app, _| {
        app.settings.open();
        app.settings.show(Page::Shortcuts);
    });
    settle(&mut rt, &woken);
    let listed = [
        "Mail-New Message-single",
        "Message List-Next Message-chord",
        "Messages-Archive-single",
        "Answering-Reply-chord",
        "Conversation-Expand All-single",
        "Calendar-Go to Today-single",
        "View-Show Calendar-chord",
        "Writing-Send-chord",
    ];
    for key in listed {
        assert!(rt.find(&format!("settings-shortcut-{key}")).is_some(), "{key} is listed");
    }
}

#[test]
fn each_line_of_the_shortcuts_page_has_a_key_of_its_own() {
    let (mut rt, woken, _) = reading_inbox();
    rt.update(|app, _| {
        app.settings.open();
        app.settings.show(Page::Shortcuts);
    });
    settle(&mut rt, &woken);
    let lines: Vec<String> = rt
        .elements()
        .into_iter()
        .filter_map(|element| element.key)
        .filter(|key| key.starts_with("settings-shortcut-") && !key.ends_with("-single") && !key.ends_with("-chord"))
        .collect();
    let mut seen = std::collections::HashSet::new();
    let twice: Vec<&String> = lines.iter().filter(|key| !seen.insert(*key)).collect();
    assert!(twice.is_empty(), "lines keyed alike: {twice:?}");
}

#[test]
fn x_checks_rows_as_j_moves_on_and_e_archives_the_checked_ones() {
    let (mut rt, _woken, open) = reading_inbox();
    let listed = rows(&rt.state);
    type_key(&mut rt, 'x');
    assert_eq!(rt.state.selection.open(), None, "a checked row is not open");
    type_key(&mut rt, 'j');
    type_key(&mut rt, 'j');
    assert_eq!(rt.state.selection.cursor(), Some(listed[2]), "the keyboard moved on");
    type_key(&mut rt, 'x');
    let mut checked: Vec<MessageId> = rt.state.selection.messages().collect();
    checked.sort_unstable();
    let mut wanted = vec![open, listed[2]];
    wanted.sort_unstable();
    assert_eq!(checked, wanted, "the row passed over stays unchecked");

    type_key(&mut rt, 'e');
    assert!(filed_in(&rt, open, fixture::PERSONAL_ARCHIVE));
    assert!(filed_in(&rt, listed[2], fixture::PERSONAL_ARCHIVE));
    assert!(filed_in(&rt, listed[1], fixture::PERSONAL_INBOX), "unchecked, kept");
}

#[test]
fn j_opens_the_next_row_while_one_is_open_and_o_u_open_and_close() {
    let (mut rt, _woken, open) = reading_inbox();
    let listed = rows(&rt.state);
    type_key(&mut rt, 'j');
    assert_eq!(rt.state.selection.open(), Some(listed[1]));
    type_key(&mut rt, 'u');
    assert_eq!(rt.state.selection.open(), None, "u goes back to the list");
    type_key(&mut rt, 'o');
    assert_eq!(rt.state.selection.open(), Some(listed[1]), "o opens the row the list kept its place on");
    type_key(&mut rt, 'k');
    assert_eq!(rt.state.selection.open(), Some(open));
}

#[test]
fn g_then_a_letter_goes_to_a_mailbox_and_waits_for_no_longer_than_a_moment() {
    let (mut rt, _woken, _) = reading_inbox();
    type_key(&mut rt, 'g');
    type_key(&mut rt, 's');
    assert_eq!(rt.state.scope, Scope::Flagged);
    type_key(&mut rt, 'g');
    type_key(&mut rt, 'd');
    assert_eq!(rt.state.scope, Scope::Mailbox(fixture::PERSONAL_DRAFTS), "the first account's Drafts");
    type_key(&mut rt, 'g');
    type_key(&mut rt, 'i');
    assert_eq!(rt.state.scope, Scope::AllInboxes);

    // A g left waiting too long leads nothing: the i after it moves to the Inbox as i alone would.
    rt.state.open_scope(Scope::Mailbox(fixture::PERSONAL_INBOX));
    type_key(&mut rt, 'g');
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
    type_key(&mut rt, 't');
    assert_eq!(rt.state.scope, Scope::Mailbox(fixture::PERSONAL_INBOX), "t alone does nothing here");
}

#[test]
fn star_then_a_letter_checks_a_kind_of_row() {
    let (mut rt, _woken, open) = reading_inbox();
    type_key(&mut rt, 'U');
    let kind = |rt: &Runtime<App>, read: bool| -> Vec<MessageId> {
        let mut ids: Vec<MessageId> = rows(&rt.state)
            .into_iter()
            .filter(|id| rt.state.store.message(*id).is_some_and(|m| m.is_read() == read))
            .collect();
        ids.sort_unstable();
        ids
    };
    let checked = |rt: &Runtime<App>| -> Vec<MessageId> {
        let mut ids: Vec<MessageId> = rt.state.selection.messages().collect();
        ids.sort_unstable();
        ids
    };
    let unread = kind(&rt, false);
    assert!(unread.contains(&open));
    type_key(&mut rt, '*');
    type_key(&mut rt, 'u');
    assert_eq!(checked(&rt), unread);
    assert_eq!(kind(&rt, false), unread, "checking reads nothing");
    type_key(&mut rt, '*');
    type_key(&mut rt, 'a');
    assert_eq!(checked(&rt).len(), rows(&rt.state).len());
    type_key(&mut rt, '*');
    type_key(&mut rt, 'n');
    assert!(rt.state.selection.is_empty());
}

#[test]
fn z_takes_back_and_question_mark_lists_the_keys() {
    let (mut rt, _woken, open) = reading_inbox();
    type_key(&mut rt, 'e');
    type_key(&mut rt, 'z');
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX));
    type_key(&mut rt, '?');
    assert_eq!(rt.state.settings.page(), Some(Page::Shortcuts));
}
