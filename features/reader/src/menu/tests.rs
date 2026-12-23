use ore_core::chat::ConversationView;
use ore_core::document::Href;
use ore_core::selection::{self, Event};
use ore_core::{Action, Attachment, Document, MailIntent, MailStore, MessageId, Scope, Selection, fixture};
use ore_ui::keys::single_chord;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::tests::{Host, answered, carrying, line, picture, reading, secondary_press, settle, tab_to, texts};

/// The personal Inbox, its first message open beside it, and its rows.
fn inbox() -> (Runtime<Host>, Vec<MessageId>) {
    let store = fixture::demo();
    let rows = store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX)).into_owned();
    assert!(rows.len() >= 3, "the demo has three there");
    let rt = reading(store, Scope::Mailbox(fixture::PERSONAL_INBOX), rows[0], Document::default());
    (rt, rows)
}

/// Opens the context menu of `row`, as a right-click on it in the list does.
fn right_click(rt: &mut Runtime<Host>, row: MessageId) {
    rt.update(|host, _| open_menu(host, row, PointerPress { x: 200.0, y: 120.0 }));
    settle(rt);
}

fn pick(rt: &mut Runtime<Host>, key: &str) {
    assert!(rt.find(key).is_some(), "{key} is in the menu");
    rt.click(key);
    settle(rt);
}

/// Has the store take `action` on `message`, as a change from elsewhere would.
fn apply(rt: &mut Runtime<Host>, action: Action, message: MessageId) {
    rt.update(|host, _| {
        host.store.apply(&MailIntent::new(action, [message]), fixture::DAY0).unwrap();
    });
    settle(rt);
}

fn mailboxes(rt: &Runtime<Host>, message: MessageId) -> Vec<ore_core::MailboxId> {
    rt.state.store.message(message).map(|m| m.mailboxes.clone()).unwrap_or_default()
}

#[test]
fn the_menu_files_moves_and_marks_as_the_toolbar_does() {
    let (mut rt, rows) = inbox();
    right_click(&mut rt, rows[1]);
    for key in ["archive", "junk", "trash", "move", "read", "flag"] {
        assert!(rt.find(&format!("reader-menu-{key}")).is_some(), "{key}");
    }
    assert!(rt.find("reader-menu-delete").is_none(), "kept mail isn't deleted for good");
    assert_eq!(rt.state.reader.menu_messages(), [rows[1]], "the list outlines the row");
}

#[test]
fn the_menu_names_its_keys_as_the_platform_writes_them() {
    let (mut rt, rows) = inbox();
    right_click(&mut rt, rows[1]);
    let shortcut = |item: &str| {
        let row = format!("reader-menu-{item}/");
        let shown = rt.elements().into_iter().find(|e| e.path.contains(&row) && e.key.as_deref() == Some("shortcut"));
        shown.and_then(|element| element.text).unwrap_or_default()
    };
    assert_eq!(shortcut("archive"), "E", "e, as its keycap reads");
    let marks = [single_chord('I').label(), single_chord('U').label()];
    assert!(marks.contains(&shortcut("read")), "⇧I or Shift+I, not shift+i: {}", shortcut("read"));
}

#[test]
fn a_menu_on_a_row_not_chosen_acts_on_it_and_leaves_the_open_message_open() {
    let (mut rt, rows) = inbox();
    right_click(&mut rt, rows[1]);
    pick(&mut rt, "reader-menu-archive");
    assert_eq!(mailboxes(&rt, rows[1]), [fixture::PERSONAL_ARCHIVE]);
    assert_eq!(mailboxes(&rt, rows[0]), [fixture::PERSONAL_INBOX]);
    assert_eq!(rt.state.selection, Selection::One(rows[0]));
    assert!(!rt.state.reader.is_asking(), "the menu closed");
    assert!(rt.state.reader.menu_messages().is_empty());
}

#[test]
fn a_menu_on_a_chosen_row_acts_on_every_chosen_message() {
    let (mut rt, rows) = inbox();
    rt.update(|host, _| {
        let effect = selection::step(&mut host.selection, Event::ExtendTo(rows[1]), &rows.clone().into());
        assert_eq!(effect, selection::Effect::Left);
        host.reader.leave();
    });
    let flagged = |rt: &Runtime<Host>, id: MessageId| rt.state.store.message(id).unwrap().is_flagged();
    let third = flagged(&rt, rows[2]);
    right_click(&mut rt, rows[1]);
    pick(&mut rt, "reader-menu-flag");
    assert!(rows[..2].iter().all(|id| flagged(&rt, *id)));
    assert_eq!(flagged(&rt, rows[2]), third, "the row not chosen is left as it was");
}

#[test]
fn a_row_opens_in_a_tab_of_its_own_and_several_conversations_do_not() {
    let (mut rt, rows) = inbox();
    right_click(&mut rt, rows[1]);
    pick(&mut rt, "reader-menu-open-in-tab");
    assert_eq!(rt.state.opened_in_tabs, [rows[1]]);
    assert!(!rt.state.reader.is_asking(), "the menu closed");
    assert_eq!(rt.state.selection, Selection::One(rows[0]), "and the open message stays open");

    rt.update(|host, _| {
        let effect = selection::step(&mut host.selection, Event::ExtendTo(rows[1]), &rows.clone().into());
        assert_eq!(effect, selection::Effect::Left);
        host.reader.leave();
    });
    right_click(&mut rt, rows[0]);
    assert!(rt.find("reader-menu-open-in-tab").is_none(), "a tab is about one of them");
}

#[test]
fn a_row_is_offered_no_tab_of_its_own_where_the_window_works_without_tabs() {
    let (mut rt, rows) = inbox();
    rt.update(|host, _| host.window_tabs = false);
    right_click(&mut rt, rows[1]);
    assert!(rt.find("reader-menu-flag").is_some(), "the menu opens");
    assert!(rt.find("reader-menu-open-in-tab").is_none());
}

#[test]
fn the_menu_adds_its_messages_to_the_assistant_where_there_is_one() {
    let (mut rt, rows) = inbox();
    right_click(&mut rt, rows[1]);
    assert!(rt.find("reader-menu-assistant").is_none(), "no assistant, nothing to add to");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);

    // Set up or not yet: adding sends the person to finish, as its button does.
    rt.update(|host, _| host.assistant = crate::tests::offering(ore_ai::Offer::Unready));
    right_click(&mut rt, rows[1]);
    pick(&mut rt, "reader-menu-assistant");
    assert_eq!(rt.state.added_to_assistant, [vec![rows[1]]]);
    assert!(!rt.state.reader.is_asking(), "the menu closed");
    assert_eq!(rt.state.selection, Selection::One(rows[0]), "and the open message stays open");

    // On a chosen row, every chosen message goes.
    rt.update(|host, _| {
        let effect = selection::step(&mut host.selection, Event::ExtendTo(rows[1]), &rows.clone().into());
        assert_eq!(effect, selection::Effect::Left);
        host.reader.leave();
    });
    right_click(&mut rt, rows[0]);
    pick(&mut rt, "reader-menu-assistant");
    let mut added = rt.state.added_to_assistant[1].clone();
    added.sort();
    let mut chosen = rows[..2].to_vec();
    chosen.sort();
    assert_eq!(added, chosen);
}

#[test]
fn move_to_opens_beside_the_menu_and_moves_its_messages() {
    let (mut rt, rows) = inbox();
    right_click(&mut rt, rows[1]);
    pick(&mut rt, "reader-menu-move");
    pick(&mut rt, &format!("menu-move-to-{}", fixture::RECEIPTS.0));
    assert_eq!(mailboxes(&rt, rows[1]), [fixture::RECEIPTS]);
    assert!(!rt.state.reader.is_asking());

    right_click(&mut rt, rows[0]);
    pick(&mut rt, "reader-menu-move");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.find(&format!("menu-move-to-{}", fixture::RECEIPTS.0)).is_none());
}

#[test]
fn in_trash_the_menu_deletes_for_good_once_the_person_confirms() {
    let (mut rt, rows) = inbox();
    apply(&mut rt, Action::Trash, rows[1]);
    right_click(&mut rt, rows[1]);
    assert!(rt.find("reader-menu-archive").is_none(), "mail thrown away goes back or out for good");
    pick(&mut rt, "reader-menu-delete");
    assert!(texts(&rt).iter().any(|text| text == "Delete this message forever?"));
    pick(&mut rt, "reader-delete-confirm");
    assert!(rt.state.store.message(rows[1]).is_none());
    assert_eq!(rt.state.selection, Selection::One(rows[0]));
}

#[test]
fn escape_closes_the_menu_and_a_message_gone_takes_it_away() {
    let (mut rt, rows) = inbox();
    right_click(&mut rt, rows[1]);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.find("reader-menu-menu").is_none());
    assert!(!rt.state.reader.is_asking());

    apply(&mut rt, Action::Trash, rows[1]);
    right_click(&mut rt, rows[1]);
    apply(&mut rt, Action::DeleteForever, rows[1]);
    assert!(rt.find("reader-menu-menu").is_none(), "nothing left to act on");
}

#[test]
fn the_menu_labels_mail_that_has_labels_from_its_own_submenu() {
    let store = fixture::demo();
    let design = store.messages_in(Scope::Mailbox(fixture::DESIGN))[0];
    let mut rt = reading(store, Scope::Mailbox(fixture::WORK_INBOX), design, Document::default());
    right_click(&mut rt, design);
    assert!(rt.find("reader-menu-move").is_some());
    pick(&mut rt, "reader-menu-label");
    pick(&mut rt, &format!("menu-label-as-{}", fixture::RELEASE.0));
    assert!(mailboxes(&rt, design).contains(&fixture::RELEASE));
    assert!(mailboxes(&rt, design).contains(&fixture::WORK_INBOX), "labelling moves nothing");

    let (mut rt, rows) = inbox();
    right_click(&mut rt, rows[1]);
    assert!(rt.find("reader-menu-label").is_none(), "mail in folders has no labels");
}

#[test]
fn the_menu_mutes_a_conversation_and_offers_to_unmute_it_after() {
    let (mut rt, rows) = inbox();
    right_click(&mut rt, rows[1]);
    assert!(texts(&rt).iter().any(|t| t == "Mute"));
    pick(&mut rt, "reader-menu-mute");
    assert!(rt.state.store.is_muted(rows[1]));
    assert!(!mailboxes(&rt, rows[1]).contains(&fixture::PERSONAL_INBOX), "archived");

    right_click(&mut rt, rows[1]);
    assert!(texts(&rt).iter().any(|t| t == "Unmute"));
    pick(&mut rt, "reader-menu-mute");
    assert!(!rt.state.store.is_muted(rows[1]));
}

#[test]
fn the_menu_forwards_its_messages_as_files() {
    let (mut rt, rows) = inbox();
    rt.update(|host, _| {
        let effect = selection::step(&mut host.selection, Event::ExtendTo(rows[1]), &rows.clone().into());
        assert_eq!(effect, selection::Effect::Left);
        host.reader.leave();
    });
    right_click(&mut rt, rows[1]);
    pick(&mut rt, "reader-menu-forward-attached");
    assert_eq!(rt.state.forwarded_attached.len(), 1);
    let mut forwarded = rt.state.forwarded_attached[0].clone();
    forwarded.sort_unstable();
    let mut chosen = crate::stood_for(&rt.state, rows[..2].to_vec());
    chosen.sort_unstable();
    assert_eq!(forwarded, chosen, "every chosen message");
    assert!(rt.find("reader-menu").is_none(), "and the menu closes");
}

#[test]
fn a_messages_more_button_opens_its_menu_to_answer_print_and_download_it() {
    let (mut rt, rows) = inbox();
    let more = format!("reader-message-{}-more", rows[0].0);
    assert!(rt.find("reader-menu-download").is_none());
    pick(&mut rt, &more);
    for key in ["reader-menu-reply", "reader-menu-forward-attached", "reader-menu-print", "reader-menu-download"] {
        assert!(rt.find(key).is_some(), "{key} is in it");
    }
    assert!(rt.find("reader-menu-copy").is_none(), "Copy is a bubble's: a thread's text is selectable");
    pick(&mut rt, "reader-menu-download");
    assert_eq!(rt.state.downloaded, [rows[0]]);

    pick(&mut rt, &more);
    pick(&mut rt, "reader-menu-print");
    assert_eq!(rt.state.printed, [vec![rows[0]]], "that message alone");
    assert!(rt.find("reader-menu-print").is_none());
}

/// In the Inbox, as Gmail lets the person's own mail be too.
fn in_inbox() -> Action {
    Action::Labels { add: vec![fixture::WORK_INBOX], remove: Vec::new() }
}

/// Gmail's ⋮ is one message's own menu: what it does, it does to that message and no other.
#[test]
fn a_messages_more_menu_acts_on_that_message_alone() {
    type Done = fn(&MailStore, MessageId) -> bool;
    let items: [(&str, Done); 4] = [
        ("reader-menu-trash", |store, id| store.is_discarded(store.message(id).unwrap())),
        ("reader-menu-archive", |store, id| !store.message(id).unwrap().mailboxes.contains(&fixture::WORK_INBOX)),
        ("reader-menu-read", |store, id| !store.message(id).unwrap().is_read()),
        ("reader-menu-flag", |store, id| store.message(id).unwrap().is_flagged()),
    ];
    for (item, done) in items {
        let (mut rt, received, reply) = answered(Scope::Mailbox(fixture::WORK_INBOX));
        // All of it read, in the Inbox and without a flag: what the menu does shows on what it did it to.
        let conversation = rt.state.store.conversation_at(received);
        rt.update(|host, _| {
            for action in [Action::MarkRead(true), Action::Flag(false), in_inbox()] {
                host.store.apply(&MailIntent::new(action, conversation.iter().copied()), fixture::DAY0).unwrap();
            }
        });
        settle(&mut rt);
        assert!(conversation.contains(&reply) && !conversation.iter().any(|id| done(&rt.state.store, *id)));

        pick(&mut rt, &format!("reader-message-{}-more", received.0));
        pick(&mut rt, item);
        let changed: Vec<MessageId> = conversation.iter().copied().filter(|id| done(&rt.state.store, *id)).collect();
        assert_eq!(changed, [received], "{item}");
    }
}

#[test]
fn a_messages_own_menu_labels_that_message_and_ticks_what_it_wears_itself() {
    let (mut rt, received, reply) = answered(Scope::Mailbox(fixture::WORK_INBOX));
    let wears = |rt: &Runtime<Host>, id| mailboxes(rt, id).contains(&fixture::RELEASE);
    let pick_label = |rt: &mut Runtime<Host>| {
        pick(rt, &format!("reader-message-{}-more", received.0));
        pick(rt, "reader-menu-label");
        pick(rt, &format!("menu-label-as-{}", fixture::RELEASE.0));
    };
    pick_label(&mut rt);
    assert!(wears(&rt, received) && !wears(&rt, reply));
    pick_label(&mut rt);
    assert!(!wears(&rt, received), "it wears it whole, whatever the rest of the conversation does");
}

/// It is conversations that are muted: from a message's own menu too, all of one leaves the Inbox.
#[test]
fn muting_from_a_messages_own_menu_mutes_its_conversation_whole() {
    let (mut rt, received, reply) = answered(Scope::Mailbox(fixture::WORK_INBOX));
    apply(&mut rt, in_inbox(), reply);
    pick(&mut rt, &format!("reader-message-{}-more", received.0));
    pick(&mut rt, "reader-menu-mute");
    for id in [received, reply] {
        assert!(!mailboxes(&rt, id).contains(&fixture::WORK_INBOX), "{id:?}");
    }
}

fn on_the_web() -> ImageSource {
    ImageSource::Remote(Href::parse("https://x.example/hero.png").expect("an address"))
}

/// A message whose page shows the chart it carries, `size` large, then one on the web; the chart
/// is called `name`.
fn charted(name: &str, size: (u32, u32)) -> (Runtime<Host>, MessageId) {
    let chart = Attachment {
        part: "1.2".to_owned(),
        name: name.to_owned(),
        mime_type: "image/png".to_owned(),
        size: 48_000,
        inline: true,
        content_id: Some("Chart@Example".to_owned()),
        ..Attachment::default()
    };
    let (mut rt, message) = carrying(vec![chart], (900.0, 700.0));
    let document = Document::new(
        vec![line(vec![picture(0, "Chart", Some(size))]), line(vec![picture(1, "Hero", Some((200, 100)))])],
        vec![ImageSource::Attached("chart@example".to_owned()), on_the_web()],
    );
    rt.update(|host, _| {
        host.bodies.insert(message, Some(document));
    });
    settle(&mut rt);
    (rt, message)
}

/// The first `count` items of the menu that is open, by their words.
fn first_items(rt: &Runtime<Host>, count: usize) -> Vec<String> {
    let items = rt.elements().into_iter().filter(|e| e.role == "menuitem").filter_map(|e| e.label.or(e.text));
    items.take(count).collect()
}

#[test]
fn the_menu_of_a_picture_a_message_carries_starts_with_opening_and_saving_it() {
    for view in [ConversationView::Thread, ConversationView::Chat] {
        let (mut rt, message) = charted("chart.png", (400, 200));
        rt.update(|host, _| host.conversation_view = view);
        settle(&mut rt);
        let shown = format!("reader-picture-{}-0", message.0);
        secondary_press(&mut rt, &shown);
        assert_eq!(first_items(&rt, 3), ["Open Picture", "Save Picture…", "Reply"], "read as {view:?}");
        assert_eq!(rt.state.reader.menu_messages(), [message]);

        pick(&mut rt, "reader-menu-open-picture");
        assert_eq!(rt.state.opened_files, [(message, "1.2".to_owned())]);
        assert!(!rt.state.reader.is_asking(), "the menu closed");
        secondary_press(&mut rt, &shown);
        pick(&mut rt, "reader-menu-save-picture");
        assert_eq!(rt.state.saved_files, [(message, "1.2".to_owned())]);
    }
}

#[test]
fn the_keys_reach_a_picture_to_look_at_and_not_an_icon() {
    let (mut rt, message) = charted("chart.png", (400, 200));
    tab_to(&mut rt, &format!("reader-picture-{}-0", message.0));
    rt.key(KeyEvent { key: Key::ContextMenu, mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(first_items(&rt, 1), ["Open Picture"]);

    let (mut rt, message) = charted("chart.png", (32, 32));
    let icon = format!("reader-picture-{}-0", message.0);
    assert!(rt.find(&icon).is_some());
    for _ in 0..64 {
        rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
        rt.frame(1.0 / 60.0);
        assert_ne!(rt.presented_focus_key(), Some(icon.as_str()), "a page is built of many of these");
    }
}

#[test]
fn a_picture_that_is_a_program_is_asked_about_before_it_opens() {
    let (mut rt, message) = charted("chart.exe", (400, 200));
    secondary_press(&mut rt, &format!("reader-picture-{}-0", message.0));
    pick(&mut rt, "reader-menu-open-picture");
    assert!(rt.state.opened_files.is_empty());
    assert!(rt.state.reader.is_asking());
}

#[test]
fn a_picture_on_the_web_is_no_file_to_open_or_save() {
    let (mut rt, message) = charted("chart.png", (400, 200));
    rt.update(|host, _| open_on_message(host, message, Some(&on_the_web()), PointerPress { x: 200.0, y: 120.0 }));
    settle(&mut rt);
    assert_eq!(first_items(&rt, 1), ["Reply"]);
}
