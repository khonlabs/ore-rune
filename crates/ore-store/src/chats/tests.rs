use jiff::Timestamp;
use ore_ai::{Answer, ChatChange, Exchange, KeptChat, Source};
use ore_core::{AccountId, Address, MailStore, Mailbox, MailboxId, MailboxRole, MessageId};

use crate::tests::{account, as_left_by};
use crate::{Database, Error};

const HOME: AccountId = AccountId(1);
const WORK: AccountId = AccountId(2);

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_797_000_000 + second).unwrap()
}

fn asked(question: &str, answer: &str, second: i64) -> Exchange {
    Exchange { question: question.to_owned(), answer: Answer::new(answer.to_owned()), left_out: 0, at: at(second) }
}

/// A chat about a conversation that read `accounts`' mail, one question answered in it.
fn chat(id: u64, accounts: &[AccountId]) -> KeptChat {
    KeptChat {
        id,
        about: Some(Source::Conversation(MessageId(7))),
        added: Vec::new(),
        numbers: [MessageId(7), MessageId(9)].into_iter().collect(),
        accounts: accounts.to_vec(),
        exchanges: vec![asked("What is asked of me?", "To confirm Friday [1].", 0)],
    }
}

#[test]
fn a_chat_reads_back_as_it_was_kept() {
    let mut db = Database::in_memory().unwrap();
    assert_eq!(db.chats().unwrap(), [], "none kept yet");

    let about_mail = KeptChat {
        added: vec![
            Source::Person(Address::new("Mika Tanaka", "mika@ore.example")),
            Source::Search("from:ploy \"q3 budget\"".to_owned()),
            Source::Messages { title: "3 messages".to_owned(), messages: vec![MessageId(3), MessageId(4)] },
            Source::File { message: MessageId(4), part: "2.1".to_owned() },
        ],
        exchanges: vec![
            asked("What is asked of me?", "To confirm Friday [1].\n\n```email\nFriday works.\n```", 0),
            Exchange { left_out: 12, ..asked("And of Mika?", "Nothing yet.", 60) },
        ],
        ..chat(2, &[HOME, WORK])
    };
    // One begun with no message chosen, which read nothing.
    let about_none = KeptChat {
        about: None,
        numbers: Default::default(),
        exchanges: vec![asked("How do I write a polite no?", "Thank them first.", 30)],
        ..chat(1, &[])
    };
    db.save_chats(&[ChatChange::Keep(about_mail.clone()), ChatChange::Keep(about_none.clone())]).unwrap();

    assert_eq!(db.chats().unwrap(), [about_none, about_mail], "in the order of their numbers");
}

#[test]
fn a_chat_kept_again_stands_in_place_of_what_was_and_one_forgotten_is_gone() {
    let mut db = Database::in_memory().unwrap();
    db.save_chats(&[ChatChange::Keep(chat(1, &[HOME, WORK])), ChatChange::Keep(chat(2, &[HOME]))]).unwrap();

    let mut longer = chat(1, &[WORK]);
    longer.exchanges.push(asked("By when?", "By Thursday noon [2].", 90));
    db.save_chats(&[ChatChange::Keep(longer.clone()), ChatChange::Forget(2), ChatChange::Forget(5)]).unwrap();

    assert_eq!(db.chats().unwrap(), [longer], "forgetting one never kept changes nothing");
    let read: i64 = db.connection.query_row("SELECT count(*) FROM chat_account", [], |row| row.get(0)).unwrap();
    assert_eq!(read, 1, "the accounts it read are those it reads now, and a forgotten chat's go with it");

    db.clear_chats().unwrap();
    assert_eq!(db.chats().unwrap(), []);
}

#[test]
fn a_chat_goes_with_an_account_whose_mail_it_read() {
    let mut store = MailStore::new();
    for (id, mailbox) in [(HOME, MailboxId(1)), (WORK, MailboxId(2))] {
        store.add_account(account(id), vec![Mailbox::new(mailbox, id, MailboxRole::Inbox, "INBOX")]).unwrap();
    }
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    let (of_home, of_both, of_work, of_none) =
        (chat(1, &[HOME]), chat(2, &[HOME, WORK]), chat(3, &[WORK]), chat(4, &[]));
    db.save_chats(&[&of_home, &of_both, &of_work, &of_none].map(|chat| ChatChange::Keep(chat.clone()))).unwrap();

    store.remove_account(HOME).unwrap();
    db.save(&store.take_changes()).unwrap();

    assert_eq!(db.chats().unwrap(), [of_work, of_none], "an answer may say what the account's mail says");
    assert!(db.scrub_due().unwrap(), "and the scrub the removal owes clears what the log kept of them");
}

#[test]
fn a_chat_no_ore_writes_is_refused() {
    let mut db = Database::in_memory().unwrap();
    db.save_chats(&[ChatChange::Keep(chat(1, &[HOME]))]).unwrap();
    for kept in ["[]", "{\"about\":{\"type\":\"folder\"}}", "{\"exchanges\":[{\"question\":\"When?\"}]}", "not json"] {
        db.connection.execute("UPDATE chat SET kept = ?1", [kept]).unwrap();
        assert!(matches!(db.chats(), Err(Error::Corrupt(_))), "{kept}");
    }
}

#[test]
fn a_file_from_before_chats_were_kept_takes_them_once_opened() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    drop(Database::open(&path).unwrap());
    as_left_by(&path, 15);

    let mut db = Database::open(&path).unwrap();
    db.save_chats(&[ChatChange::Keep(chat(1, &[HOME]))]).unwrap();
    assert_eq!(db.chats().unwrap(), [chat(1, &[HOME])]);
}

#[test]
fn a_file_from_before_ids_were_kept_goes_on_past_every_one_its_chats_name() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Mail.sqlite");
    let named = |chat: KeptChat| {
        let mut db = Database::open(&path).unwrap();
        db.save_chats(&[ChatChange::Keep(chat)]).unwrap();
        drop(db);
        as_left_by(&path, 27);
        Database::open(&path).unwrap().kept().unwrap().last_message
    };
    // Its one answer leaves out 99 messages, which is no message's id, nor is the time it came.
    let plain = KeptChat { exchanges: vec![Exchange { left_out: 99, ..asked("?", "", 0) }], ..chat(1, &[HOME]) };
    assert_eq!(named(plain.clone()), Some(MessageId(9)), "by the numbers its answers cite");
    let file = Source::File { message: MessageId(12), part: "2".to_owned() };
    assert_eq!(named(KeptChat { added: vec![file], ..plain.clone() }), Some(MessageId(12)));
    let several = Source::Messages { title: "2 messages".to_owned(), messages: vec![MessageId(3), MessageId(15)] };
    assert_eq!(named(KeptChat { added: vec![several], ..plain.clone() }), Some(MessageId(15)));
    let about = Some(Source::Conversation(MessageId(20)));
    assert_eq!(named(KeptChat { about, ..plain }), Some(MessageId(20)));
}

#[test]
fn a_chat_that_cant_be_read_keeps_no_mail_from_coming_up_to_date() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Mail.sqlite");
    Database::open(&path).unwrap().save_chats(&[ChatChange::Keep(chat(1, &[HOME]))]).unwrap();
    as_left_by(&path, 27);
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection.execute("INSERT INTO chat (id, kept) VALUES (2, 'half of {')", []).unwrap();
    drop(connection);

    let db = Database::open(&path).unwrap();
    assert_eq!(db.kept().unwrap().last_message, Some(MessageId(9)), "by the one that can");
    assert!(matches!(db.chats(), Err(Error::Corrupt(_))), "which is for who reads the chats to see to");
}
