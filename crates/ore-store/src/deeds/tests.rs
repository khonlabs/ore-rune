use ore_core::{Category, MailStore, Mailbox, MailboxRole, NewMessage, Timestamp};

use super::*;
use crate::Database;
use crate::tests::{HOME, account, as_left_by, saved};

const INBOX: MailboxId = MailboxId(1);

#[test]
fn every_kind_of_action_reads_back_as_it_was_kept() {
    let until = Timestamp::from_second(1_800_000_000).unwrap();
    let [one, two] = [MailboxId(1), MailboxId(2)];
    for action in [
        Action::MarkRead(true),
        Action::MarkRead(false),
        Action::Flag(false),
        Action::MarkImportant(true),
        Action::Archive,
        Action::Trash,
        Action::MarkJunk,
        Action::MoveToInbox,
        Action::Move { to: one, from: Some(two) },
        Action::Move { to: one, from: None },
        Action::Labels { add: vec![one], remove: vec![two] },
        Action::Snooze { until },
        Action::Mute(true),
        Action::Sort(Category::Social),
        Action::DeleteForever,
    ] {
        assert_eq!(read(&written(&action)).unwrap(), action);
    }
    for unread in ["{}", "{\"type\":\"burn\"}", "{\"type\":\"move\"}", "{\"type\":\"move\",\"to\":\"Work\"}"] {
        assert!(matches!(read(&json::parse(unread, "deed").unwrap()), Err(Error::Corrupt(_))), "{unread}");
    }
}

#[test]
fn what_was_done_to_a_conversation_is_kept_until_it_is_over() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    drop(Database::open(&path).unwrap());
    as_left_by(&path, 31);

    let mut store = MailStore::new();
    store.add_account(account(HOME), vec![Mailbox::new(INBOX, HOME, MailboxRole::Inbox, "INBOX")]).unwrap();
    let mut messages = Vec::new();
    for (name, second) in [("notes", 10), ("answer", 20)] {
        let new = NewMessage {
            account: HOME,
            mailboxes: vec![INBOX],
            message_id: Some(format!("<{name}@example.com>").into()),
            references: ["<notes@example.com>".into()].into(),
            received: Timestamp::from_second(second).unwrap(),
            ..NewMessage::default()
        };
        messages.push(store.ingest(new).unwrap());
    }
    let first = store.note_deed(messages[0], Action::Archive, Timestamp::from_second(30).unwrap()).unwrap();
    let second = store.note_deed(messages[1], Action::MarkRead(true), Timestamp::from_second(31).unwrap()).unwrap();
    assert_eq!(store.deeds().next().unwrap().1.seen.held.len(), 2);
    let changes = store.take_changes();
    let kept = saved(&changes).beside.deeds;
    let load = || Database::open(&path).unwrap().kept().unwrap().beside.deeds;
    Database::open(&path).unwrap().save(&changes).unwrap();
    assert_eq!(load(), kept);

    store.forget_deed(first);
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    assert_eq!(load().iter().map(|(id, _)| *id).collect::<Vec<_>>(), [second]);
    store.remove_account(HOME).unwrap();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    assert_eq!(load(), []);
}
