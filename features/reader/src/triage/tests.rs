use ore_core::{Document, MailStore, Scope, Selection, fixture};
use rune::{Key, KeyPlatform, Mods, Runtime};

use super::*;
use crate::tests::{Host, answered, command as command_mods, press, reading, rect, settle, texts, type_key};

/// The first message `scope` lists, open beside it.
fn open_first(scope: Scope) -> (Runtime<Host>, MessageId) {
    let store = fixture::demo();
    let first = store.messages_in(scope)[0];
    (reading(store, scope, first, Document::default()), first)
}

fn run_now(rt: &mut Runtime<Host>, command: Command) -> bool {
    let mut ran = false;
    rt.update(|host, _| ran = run(host, command));
    settle(rt);
    ran
}

fn mailboxes(rt: &Runtime<Host>, message: MessageId) -> Vec<MailboxId> {
    rt.state.store.message(message).map(|m| m.mailboxes.to_vec()).unwrap_or_default()
}

/// The keys `command` comes with.
fn keys(command: Command) -> Keys {
    binding(command).map_or(Keys::NONE, |binding| binding.keys)
}

fn discarded(store: &MailStore, message: MessageId) -> Option<Discarded> {
    store.discarded(store.message(message).unwrap())
}

#[test]
fn single_keys_are_gmails_and_delete_moves_to_trash_too() {
    let single = |command| keys(command).single;
    assert_eq!(single(Command::Archive), Some('e'));
    assert_eq!(single(Command::Junk), Some('!'));
    assert_eq!(single(Command::Trash), Some('#'));
    assert_eq!(single(Command::MoveToInbox), Some('i'));
    assert_eq!(single(Command::MarkRead(true)), Some('I'), "shifted letters are keys of their own");
    assert_eq!(single(Command::MarkRead(false)), Some('U'));
    assert_eq!(single(Command::ToggleFlag), Some('s'));
    assert_eq!(single(Command::MoveTo), Some('v'));
    assert_eq!(keys(Command::DeleteForever), Keys::chords(&[]), "it is asked first");
    assert_eq!(
        keys(Command::Trash).chords.first(),
        Some(&Chord::new(ChordKey::Backspace)),
        "⌫ works with single keys off"
    );
}

#[test]
fn apple_mails_chords_run_their_commands_with_or_without_single_keys() {
    let chord = |command| keys(command).chords.first().map(ToString::to_string);
    assert_eq!(chord(Command::Junk).as_deref(), Some("mod+shift+j"));
    assert_eq!(chord(Command::MarkRead(true)).as_deref(), Some("mod+shift+u"));
    assert_eq!(chord(Command::MarkRead(false)).as_deref(), Some("mod+alt+u"));
    assert_eq!(chord(Command::ToggleFlag).as_deref(), Some("mod+shift+l"));
    // ⌃⌘ would be Ctrl alone elsewhere: Ctrl+A selects all.
    let chords = |command| keys(command).chords.iter().map(ToString::to_string).collect::<Vec<_>>();
    let on_a_mac =
        |chord: &str| if KeyPlatform::current() == KeyPlatform::Mac { vec![chord.to_owned()] } else { vec![] };
    assert_eq!(chords(Command::Archive), on_a_mac("mod+ctrl+a"));
    assert_eq!(chords(Command::MoveToInbox), on_a_mac("mod+ctrl+i"));
    assert!(chords(Command::MoveTo).is_empty(), "Move to… asks where: v alone");

    let (mut rt, open) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let shift_command = Mods { shift: true, ..command_mods() };
    let option_command = Mods { alt: true, ..command_mods() };
    assert!(press(&mut rt, Key::Command('l'), shift_command));
    assert!(rt.state.store.message(open).unwrap().is_flagged());
    assert!(press(&mut rt, Key::Command('u'), option_command));
    assert!(!rt.state.store.message(open).unwrap().is_read());
    assert!(press(&mut rt, Key::Command('u'), shift_command));
    assert!(rt.state.store.message(open).unwrap().is_read());
    assert!(press(&mut rt, Key::Command('j'), shift_command));
    assert_eq!(mailboxes(&rt, open), [fixture::PERSONAL_JUNK]);
}

#[test]
fn a_command_reads_for_the_chosen_messages_as_the_toolbar_names_it() {
    let (mut rt, open) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let offered = |rt: &Runtime<Host>, command| {
        let store = &rt.state.store;
        let chosen: Vec<&Message> = rt.state.selection.messages().filter_map(|id| store.message(id)).collect();
        let offer = offer(store, &rt.state.keymap, command, &chosen, &whole_rows(&rt.state, &chosen));
        (offer.title, offer.enabled)
    };
    assert_eq!(offered(&rt, Command::Junk), ("Move to Junk", true));
    assert_eq!(offered(&rt, Command::Trash), ("Move to Trash", true));
    assert_eq!(offered(&rt, Command::MoveTo), ("Move to…", true));
    assert_eq!(offered(&rt, Command::ToggleFlag), ("Flag", true));
    assert!(!offered(&rt, Command::DeleteForever).1, "kept mail isn't deleted for good");

    run_now(&mut rt, Command::MarkRead(true));
    run_now(&mut rt, Command::ToggleFlag);
    assert_eq!(offered(&rt, Command::MarkRead(true)), ("Mark as Read", false), "it is read");
    assert_eq!(offered(&rt, Command::MarkRead(false)), ("Mark as Unread", true));
    assert_eq!(offered(&rt, Command::ToggleFlag), ("Unflag", true));

    run_now(&mut rt, Command::Junk);
    assert_eq!(offered(&rt, Command::Junk), ("Not Junk", true));
    assert_eq!(offered(&rt, Command::DeleteForever), ("Delete Forever…", true));
    run_now(&mut rt, Command::Trash);
    assert_eq!(discarded(&rt.state.store, open), Some(Discarded::Trash));
    assert_eq!(offered(&rt, Command::Trash), ("Delete Forever…", true));

    rt.update(|host, _| host.selection = Selection::None);
    for command in [Command::Archive, Command::Trash, Command::MoveTo, Command::MarkRead(false)] {
        assert!(!offered(&rt, command).1, "nothing chosen: {command:?}");
    }
    assert_eq!(offered(&rt, Command::ToggleFlag).0, "Flag");
}

#[test]
fn typed_keys_run_their_command_and_both_delete_keys_move_to_trash() {
    let (mut rt, open) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    assert!(type_key(&mut rt, 's'));
    assert!(rt.state.store.message(open).unwrap().is_flagged());
    assert!(!type_key(&mut rt, 'S'), "a capital is a key of its own");

    assert!(press(&mut rt, Key::Delete, Mods::default()));
    assert_eq!(mailboxes(&rt, open), [fixture::PERSONAL_TRASH]);
    assert!(type_key(&mut rt, 'i'));
    assert!(press(&mut rt, Key::Backspace, Mods::default()));
    assert_eq!(mailboxes(&rt, open), [fixture::PERSONAL_TRASH]);
}

#[test]
fn settings_lists_every_command_with_a_key_once() {
    let listed = shortcuts(&Keymap::default());
    assert_eq!(listed.len(), KEYS.len());
    assert_eq!((listed[0].does, listed[0].keys), ("Archive", keys(Command::Archive)));
    assert_eq!(listed[0].keys.single, Some('e'));
    assert!(listed.iter().all(|shortcut| shortcut.does != Command::DeleteForever.title()));
}

#[test]
fn commands_file_and_mark_the_open_message() {
    let (mut rt, open) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    assert!(run_now(&mut rt, Command::ToggleFlag));
    assert!(rt.state.store.message(open).unwrap().is_flagged());
    assert!(run_now(&mut rt, Command::MarkRead(false)));
    assert!(!rt.state.store.message(open).unwrap().is_read());

    assert!(run_now(&mut rt, Command::Junk));
    assert_eq!(mailboxes(&rt, open), [fixture::PERSONAL_JUNK]);
    assert!(run_now(&mut rt, Command::Junk), "in Junk, it is the way out");
    assert_eq!(mailboxes(&rt, open), [fixture::PERSONAL_INBOX]);
    assert!(run_now(&mut rt, Command::Archive));
    assert_eq!(mailboxes(&rt, open), [fixture::PERSONAL_ARCHIVE]);
    assert!(run_now(&mut rt, Command::MoveToInbox));
    assert_eq!(mailboxes(&rt, open), [fixture::PERSONAL_INBOX]);

    rt.update(|host, _| host.selection = Selection::None);
    assert!(!run_now(&mut rt, Command::Archive), "nothing open, nothing to do");
}

#[test]
fn the_toolbar_offers_the_way_back_and_the_way_out_for_mail_thrown_away() {
    let (mut rt, open) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let offered = |rt: &Runtime<Host>| -> Vec<&str> {
        ["archive", "junk", "trash", "inbox", "delete", "move", "read", "flag"]
            .into_iter()
            .filter(|key| rt.find(&format!("reader-{key}")).is_some())
            .collect()
    };
    assert_eq!(offered(&rt), ["archive", "junk", "trash", "move", "read", "flag"]);
    run_now(&mut rt, Command::Junk);
    assert_eq!(offered(&rt), ["trash", "inbox", "delete", "move", "read", "flag"]);
    run_now(&mut rt, Command::Trash);
    assert_eq!(discarded(&rt.state.store, open), Some(Discarded::Trash));
    assert_eq!(offered(&rt), ["inbox", "delete", "move", "read", "flag"]);
}

#[test]
fn trash_again_asks_before_deleting_for_good_and_keeping_it_is_the_default() {
    let (mut rt, open) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    assert!(!run_now(&mut rt, Command::DeleteForever), "kept mail isn't deleted for good");
    assert!(rt.find("reader-delete-dialog").is_none());
    run_now(&mut rt, Command::Trash);
    assert_eq!(discarded(&rt.state.store, open), Some(Discarded::Trash));

    assert!(run_now(&mut rt, Command::Trash));
    assert!(rt.find("reader-delete-dialog").is_some());
    assert_eq!(rt.presented_focus_key(), Some("reader-delete-cancel"));
    let subject = rt.state.store.message(open).unwrap().display_subject().to_owned();
    let says = rt.elements().into_iter().find(|e| e.text.as_ref().is_some_and(|t| t.contains("gone for good")));
    let says = says.expect("it says what comes of it");
    assert!(says.text.unwrap().replace('\n', "").contains(&subject), "it says which message");
    let dialog = rect(&rt, "reader-delete-dialog");
    assert!(says.rect[0] + says.rect[2] <= dialog[0] + dialog[2], "its words wrap within it");
    rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: rune::Mods::default() });
    settle(&mut rt);
    assert!(rt.find("reader-delete-dialog").is_none());
    assert!(rt.state.store.message(open).is_some(), "Return keeps it");

    run_now(&mut rt, Command::DeleteForever);
    rt.click("reader-delete-confirm");
    settle(&mut rt);
    assert!(rt.state.store.message(open).is_none());
    assert!(!rt.state.reader.is_asking());
}

/// A list may show less of a conversation than its row stands for, as a search does; the question says
/// how much goes, and what was put back while it was open stays.
#[test]
fn a_conversation_in_trash_is_deleted_whole_but_for_what_was_put_back_meanwhile() {
    let (mut rt, received, reply) = answered(Scope::Mailbox(fixture::WORK_INBOX));
    assert!(run_now(&mut rt, Command::Trash));
    let whole = rt.state.store.conversation_at(received);
    rt.update(|host, _| host.scope = Scope::Mailbox(fixture::WORK_TRASH));
    let shown = whole.len();
    let ask = |rt: &mut Runtime<Host>| {
        let mut ran = false;
        rt.update(|host, _| ran = run_on(host, Command::DeleteForever, &[received]));
        settle(rt);
        assert!(ran && rt.find("reader-delete-dialog").is_some());
    };
    ask(&mut rt);
    assert!(texts(&rt).contains(&format!("Delete {shown} messages forever?")), "{:?}", texts(&rt));

    rt.update(|host, _| {
        host.store.apply(&MailIntent::one(Action::MoveToInbox, received), fixture::DAY0).unwrap();
    });
    settle(&mut rt);
    rt.click("reader-delete-confirm");
    settle(&mut rt);
    assert!(rt.state.store.message(received).is_some(), "put back, it is kept");
    assert!(rt.state.store.message(reply).is_none());
}

#[test]
fn move_to_lists_where_the_message_can_go_and_moves_it_there() {
    let (mut rt, open) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    rt.click("reader-move");
    settle(&mut rt);
    assert!(rt.state.reader.is_asking());
    let item = |mailbox: MailboxId| format!("move-to-{}", mailbox.0);
    assert!(rt.find(&item(fixture::PERSONAL_INBOX)).is_none(), "it is there already");
    assert!(rt.find(&item(fixture::TRAVEL_JAPAN)).is_some());
    assert!(rt.find(&item(fixture::WORK_INBOX)).is_none(), "another account's");
    assert!(rt.find(&item(fixture::PERSONAL_DRAFTS)).is_none(), "mail comes there by being written");

    rt.click(&item(fixture::RECEIPTS));
    settle(&mut rt);
    assert_eq!(mailboxes(&rt, open), [fixture::RECEIPTS]);
    assert!(!rt.state.reader.is_asking());
    assert!(rt.find(&item(fixture::TRAVEL_JAPAN)).is_none(), "the menu closed");
}

/// Picked in the menu, a mailbox does what the button of its name does, and what dropping mail on it
/// in the sidebar does.
#[test]
fn move_to_junk_is_junking_and_leaves_what_the_person_wrote() {
    let (mut rt, received, reply) = answered(Scope::Mailbox(fixture::WORK_INBOX));
    run_now(&mut rt, Command::MoveTo);
    rt.click(&format!("move-to-{}", fixture::WORK_SPAM.0));
    settle(&mut rt);
    assert_eq!(discarded(&rt.state.store, received), Some(Discarded::Junk));
    assert_eq!(discarded(&rt.state.store, reply), None, "what the person wrote is no junk");
}

#[test]
fn moving_out_of_the_open_label_takes_that_label_off() {
    let store = fixture::demo();
    let design = store.messages_in(Scope::Mailbox(fixture::DESIGN))[0];
    assert!(store.message(design).unwrap().mailboxes.contains(&fixture::WORK_INBOX));
    let mut rt = reading(store, Scope::Mailbox(fixture::DESIGN), design, Document::default());
    run_now(&mut rt, Command::MoveTo);
    rt.click(&format!("move-to-{}", fixture::RELEASE.0));
    settle(&mut rt);
    assert_eq!(mailboxes(&rt, design), [fixture::RELEASE], "out of the Inbox and Design both");
}

#[test]
fn label_as_puts_a_label_on_and_takes_it_off_leaving_the_rest() {
    let store = fixture::demo();
    let design = store.messages_in(Scope::Mailbox(fixture::DESIGN))[0];
    let mut rt = reading(store, Scope::Mailbox(fixture::WORK_INBOX), design, Document::default());
    assert_eq!(keys(Command::LabelAs).single, Some('l'));
    rt.click("reader-label");
    settle(&mut rt);
    let item = |label: MailboxId| format!("label-as-{}", label.0);
    assert!(rt.find(&item(fixture::DESIGN)).is_some());
    assert!(rt.find(&item(fixture::WORK_INBOX)).is_none(), "Gmail's own places aren't the person's labels");

    rt.click(&item(fixture::RELEASE));
    settle(&mut rt);
    let wears = |rt: &Runtime<Host>| mailboxes(rt, design);
    assert!(wears(&rt).contains(&fixture::RELEASE) && wears(&rt).contains(&fixture::DESIGN), "{:?}", wears(&rt));
    assert!(wears(&rt).contains(&fixture::WORK_INBOX), "labelling moves nothing");
    assert!(!rt.state.reader.is_asking(), "the menu closed");

    assert!(run_now(&mut rt, Command::LabelAs));
    rt.click(&item(fixture::DESIGN));
    settle(&mut rt);
    assert!(!wears(&rt).contains(&fixture::DESIGN), "a label every one wears comes off");
}

/// The row wears a label while any message of it does, so Label as… from it goes on it whole.
#[test]
fn by_conversation_label_as_labels_the_whole_conversation_and_takes_a_label_off_all_of_it() {
    let (mut rt, received, reply) = answered(Scope::Mailbox(fixture::WORK_SENT));
    let whole = rt.state.store.conversation_at(received);
    let wearing = |rt: &Runtime<Host>| -> Vec<MessageId> {
        whole.iter().copied().filter(|id| mailboxes(rt, *id).contains(&fixture::RELEASE)).collect()
    };
    let pick = |rt: &mut Runtime<Host>| {
        assert!(run_now(rt, Command::LabelAs));
        rt.click(&format!("label-as-{}", fixture::RELEASE.0));
        settle(rt);
    };
    let on = Action::Labels { add: vec![fixture::RELEASE], remove: Vec::new() };
    rt.update(|host, _| {
        host.store.apply(&MailIntent::one(on, reply), fixture::DAY0).unwrap();
    });
    settle(&mut rt);
    assert!(whole.len() > 1 && wearing(&rt) == [reply]);

    pick(&mut rt);
    assert_eq!(wearing(&rt), whole, "worn by some, it goes on them all");
    pick(&mut rt);
    assert_eq!(wearing(&rt), [], "worn by all, it comes off them all");
}

#[test]
fn mail_in_folders_has_no_label_as() {
    let (mut rt, _) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    assert!(rt.find("reader-label").is_none());
    assert!(!run_now(&mut rt, Command::LabelAs));
}

#[test]
fn m_mutes_the_conversation_as_gmail_has_it_and_again_unmutes_it() {
    let (mut rt, open) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    rt.update(|host, _| host.single_keys = true);
    settle(&mut rt);
    assert!(rt.find("reader-muted").is_none());
    assert!(type_key(&mut rt, 'm'));
    assert!(rt.state.store.is_muted(open));
    assert!(!mailboxes(&rt, open).contains(&fixture::PERSONAL_INBOX), "out of the inbox");
    assert!(rt.find("reader-muted").is_some(), "the subject says it is muted");

    assert!(type_key(&mut rt, 'm'));
    assert!(!rt.state.store.is_muted(open), "unmuted");
    assert!(!mailboxes(&rt, open).contains(&fixture::PERSONAL_INBOX), "left where it is");
}

#[test]
fn mail_thrown_away_is_not_muted() {
    let (mut rt, _) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    assert!(run_now(&mut rt, Command::Trash));
    assert!(!run_now(&mut rt, Command::Mute));
}

#[test]
fn plus_and_minus_mark_mail_important_or_not_as_gmail_has_them_where_its_account_marks_it() {
    let (mut rt, open) = open_first(Scope::Mailbox(fixture::WORK_IMPORTANT));
    rt.update(|host, _| host.single_keys = true);
    settle(&mut rt);
    assert!(rt.find("reader-important").is_some(), "the subject says it is important");
    assert!(type_key(&mut rt, '-'));
    assert!(!mailboxes(&rt, open).contains(&fixture::WORK_IMPORTANT));
    assert!(rt.find("reader-important").is_none());
    assert!(type_key(&mut rt, '+'));
    assert!(mailboxes(&rt, open).contains(&fixture::WORK_IMPORTANT));

    let (mut rt, _) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    assert!(!run_now(&mut rt, Command::MarkImportant(true)), "IMAP folders mark no importance");
}

#[test]
fn by_conversation_mark_as_read_reads_the_whole_conversation_its_row_reads_for() {
    let store = fixture::demo();
    let design = Scope::Mailbox(fixture::DESIGN);
    let listed = store.messages_in(design);
    let row = *store
        .gather(&listed)
        .rows()
        .iter()
        .find(|row| store.conversation_at(**row).iter().any(|id| !listed.contains(id)))
        .expect("a conversation in Design with mail outside it");
    let outside = *store.conversation_at(row).iter().find(|id| !listed.contains(id)).unwrap();
    let mut rt = reading(store, design, row, Document::default());
    rt.update(|host, _| {
        host.conversations = true;
        let unread = MailIntent::one(Action::MarkRead(false), outside);
        host.store.apply(&unread, fixture::DAY0).unwrap();
    });
    settle(&mut rt);
    let offered =
        |rt: &Runtime<Host>| crate::offers(&rt.state)[2].iter().map(|o| (o.title, o.enabled)).collect::<Vec<_>>();
    assert!(offered(&rt).contains(&("Mark as Read", true)), "its row reads unread, for the mail outside Design");

    assert!(run_now(&mut rt, Command::MarkRead(true)));
    assert!(rt.state.store.message(outside).unwrap().is_read(), "the whole conversation is read");
}

/// Its row turns to unread, and offers Mark as Read, for the one message that is.
#[test]
fn by_conversation_mark_as_unread_marks_the_newest_message_that_came() {
    let (mut rt, received, _) = answered(Scope::Mailbox(fixture::WORK_INBOX));
    let whole = rt.state.store.conversation_at(received);
    let unread = |rt: &Runtime<Host>| -> Vec<MessageId> {
        let store = &rt.state.store;
        whole.iter().copied().filter(|id| !store.message(*id).unwrap().is_read()).collect()
    };
    let offered = |rt: &Runtime<Host>, title| crate::offers(&rt.state)[2].iter().any(|o| o.title == title && o.enabled);
    assert!(run_now(&mut rt, Command::MarkRead(true)));
    assert_eq!(unread(&rt), []);
    assert!(offered(&rt, "Mark as Unread") && !offered(&rt, "Mark as Read"));

    assert!(run_now(&mut rt, Command::MarkRead(false)));
    let store = &rt.state.store;
    let own = |id: &MessageId| store.is_sent(store.message(*id).unwrap());
    let newest = whole.iter().copied().rfind(|id| !own(id)).unwrap();
    assert_eq!(unread(&rt), [newest]);
    assert!(offered(&rt, "Mark as Read") && !offered(&rt, "Mark as Unread"), "it reads unread already");
    assert!(run_now(&mut rt, Command::MarkRead(true)));
    assert_eq!(unread(&rt), []);
}

#[test]
fn by_conversation_importance_is_the_whole_conversations_as_its_row_shows_it() {
    let store = fixture::demo();
    let sent = Scope::Mailbox(fixture::WORK_SENT);
    let important = store.messages_in(Scope::Mailbox(fixture::WORK_IMPORTANT))[0];
    let thread = store.message(important).unwrap().thread;
    let reply = *store
        .messages_in(sent)
        .iter()
        .find(|id| store.message(**id).unwrap().thread == thread)
        .expect("the person answered the important conversation");
    let mut rt = reading(store, sent, reply, Document::default());
    rt.update(|host, _| host.conversations = true);
    settle(&mut rt);
    let offered =
        |rt: &Runtime<Host>| crate::offers(&rt.state)[2].iter().map(|o| (o.title, o.enabled)).collect::<Vec<_>>();
    assert!(offered(&rt).contains(&("Mark as Not Important", true)), "important for the mail in the Inbox");
    assert!(rt.find("reader-important").is_some(), "the subject says so too");

    assert!(run_now(&mut rt, Command::MarkImportant(false)));
    assert!(!mailboxes(&rt, important).contains(&fixture::WORK_IMPORTANT), "the whole conversation is not important");
}

#[test]
fn by_conversation_archiving_from_sent_takes_the_conversation_out_of_the_inbox() {
    let store = fixture::demo();
    let sent = Scope::Mailbox(fixture::WORK_SENT);
    let received = store.messages_in(Scope::Mailbox(fixture::WORK_IMPORTANT))[0];
    let thread = store.message(received).unwrap().thread;
    let reply = *store
        .messages_in(sent)
        .iter()
        .find(|id| store.message(**id).unwrap().thread == thread)
        .expect("the person answered the conversation");
    let mut rt = reading(store, sent, reply, Document::default());
    rt.update(|host, _| host.conversations = true);
    settle(&mut rt);
    assert!(mailboxes(&rt, received).contains(&fixture::WORK_INBOX));

    assert!(run_now(&mut rt, Command::Archive));
    assert!(!mailboxes(&rt, received).contains(&fixture::WORK_INBOX), "the conversation left the Inbox");
    assert!(mailboxes(&rt, reply).contains(&fixture::WORK_SENT), "the reply stays in Sent");
}

#[test]
fn by_conversation_trash_throws_away_the_persons_replies_too() {
    let store = fixture::demo();
    let inbox = Scope::Mailbox(fixture::WORK_INBOX);
    let received = store.messages_in(Scope::Mailbox(fixture::WORK_IMPORTANT))[0];
    let thread = store.message(received).unwrap().thread;
    let reply = *store
        .messages_in(Scope::Mailbox(fixture::WORK_SENT))
        .iter()
        .find(|id| store.message(**id).unwrap().thread == thread)
        .expect("the person answered the conversation");
    let mut rt = reading(store, inbox, received, Document::default());
    rt.update(|host, _| host.conversations = true);
    settle(&mut rt);

    assert!(run_now(&mut rt, Command::Trash));
    for message in [received, reply] {
        let store = &rt.state.store;
        assert_eq!(store.discarded(store.message(message).unwrap()), Some(Discarded::Trash));
    }
}

/// Gmail's star: a conversation shows it while any message of it has one, so taking it off takes it
/// off them all, listed or not, and putting it on puts it on the newest.
#[test]
fn by_conversation_the_flag_is_what_the_row_shows_and_off_every_message_of_it() {
    let (mut rt, received, reply) = answered(Scope::Mailbox(fixture::WORK_INBOX));
    rt.update(|host, _| {
        host.store.apply(&MailIntent::one(Action::Flag(true), reply), fixture::DAY0).unwrap();
        for id in host.store.conversation_at(received).into_iter().filter(|id| *id != reply) {
            host.store.apply(&MailIntent::one(Action::Flag(false), id), fixture::DAY0).unwrap();
        }
    });
    settle(&mut rt);
    let flagged = |rt: &Runtime<Host>| -> Vec<MessageId> {
        let store = &rt.state.store;
        store.conversation_at(received).into_iter().filter(|id| store.message(*id).unwrap().is_flagged()).collect()
    };
    let offered = |rt: &Runtime<Host>| crate::offers(&rt.state)[2].iter().map(|o| o.title).collect::<Vec<_>>();
    assert_eq!(flagged(&rt), [reply], "the reply, in Sent alone, has the flag");
    assert!(offered(&rt).contains(&"Unflag"), "as its row in the Inbox reads");
    assert!(rt.find("reader-flagged").is_some(), "and its subject");

    assert!(run_now(&mut rt, Command::ToggleFlag));
    assert_eq!(flagged(&rt), [], "taken off where it is");
    assert!(offered(&rt).contains(&"Flag"));
    assert!(run_now(&mut rt, Command::ToggleFlag));
    let newest = *rt.state.store.conversation_at(received).last().unwrap();
    assert_eq!(flagged(&rt), [newest], "and put on the newest alone");
}
