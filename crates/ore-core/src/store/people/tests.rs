use jiff::Timestamp;

use super::*;
use crate::fixture::{self, PERSONAL};
use crate::{Account, Address, Mailbox, NewMessage, Provider};

const INBOX: MailboxId = MailboxId(1);
const SENT: MailboxId = MailboxId(2);
const JUNK: MailboxId = MailboxId(3);

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(fixture::DAY0.as_second() + seconds).unwrap()
}

/// A store with an account and no mail.
fn store() -> MailStore {
    let mut store = MailStore::new();
    let account = Account::new(PERSONAL, Provider::Imap(fixture::servers()), "me@ore.example", "Me");
    let mailbox = |id, role, name| Mailbox::new(id, PERSONAL, role, name);
    let mailboxes = vec![
        mailbox(INBOX, MailboxRole::Inbox, "INBOX"),
        mailbox(SENT, MailboxRole::Sent, "Sent"),
        mailbox(JUNK, MailboxRole::Junk, "Junk"),
    ];
    store.add_account(account, mailboxes).unwrap();
    store
}

fn message(from: Address, to: &[Address], mailbox: MailboxId, seconds: i64) -> NewMessage {
    NewMessage {
        account: PERSONAL,
        mailboxes: vec![mailbox],
        from,
        to: to.to_vec(),
        received: at(seconds),
        ..NewMessage::default()
    }
}

fn met(store: &MailStore, newest: usize, typed: &str) -> Vec<Address> {
    let mut people = People::default();
    store.meet_correspondents(&mut people, newest);
    people.matching(typed, 8)
}

#[test]
fn the_people_on_mail_are_met_from_its_from_to_and_cc_lines_never_bcc() {
    let mut store = store();
    let mut sent = message(Address::new("Me", "me@ore.example"), &[Address::new("Ploy", "ploy@ore.example")], SENT, 0);
    sent.cc = vec![Address::new("Anan", "anan@ore.example")];
    sent.bcc = vec![Address::new("Ann Secret", "ann@ore.example")];
    store.ingest(sent).unwrap();
    assert_eq!(met(&store, 10, "ploy"), [Address::new("Ploy", "ploy@ore.example")]);
    assert_eq!(met(&store, 10, "me"), [Address::new("Me", "me@ore.example")]);
    assert_eq!(met(&store, 10, "an"), [Address::new("Anan", "anan@ore.example")], "Bcc stays secret");
}

#[test]
fn only_the_newest_mail_outside_junk_is_read() {
    let mut store = store();
    let older = Address::new("Mali Old", "mali@ore.example");
    let newer = Address::new("Mana New", "mana@ore.example");
    let spam = Address::new("Mango Deals", "mango@spam.example");
    store.ingest(message(older.clone(), &[], INBOX, 0)).unwrap();
    store.ingest(message(newer.clone(), &[], INBOX, 60)).unwrap();
    store.ingest(message(spam, &[], JUNK, 120)).unwrap();
    assert_eq!(met(&store, 10, "ma"), [older.clone(), newer.clone()]);
    assert_eq!(met(&store, 1, "ma"), [newer]);
    assert!(met(&store, 0, "ma").is_empty());
}
