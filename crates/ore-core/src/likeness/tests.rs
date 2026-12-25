use super::*;
use crate::{
    Account, AccountId, Attachments, Category, ChangeSet, Flags, MailStore, MailboxRole, Provider, RemoteMailbox,
    RemoteMailboxId, RemoteRef, SyncScope, fixture,
};

fn header() -> Header {
    Header {
        reference: RemoteRef::new("1"),
        mailboxes: vec![RemoteMailboxId::new("INBOX")],
        from: Address::new("Ploy", "ploy@example.com"),
        to: vec![Address::new("Me", "me@home.example")],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: Vec::new(),
        subject: "Lunch".to_owned(),
        preview: "At noon?".to_owned(),
        received: Timestamp::from_second(1_796_428_800).unwrap(),
        flags: Flags::empty(),
        message_id: Some("<1@example.com>".to_owned()),
        original_message_id: None,
        in_reply_to: None,
        references: Vec::new(),
        thread_hint: None,
        size: None,
        attachments: Attachments::default(),
        draft_id: None,
        version: None,
        revised: false,
        list_id: None,
        category: Category::Primary,
    }
}

/// The likeness of the message `header` makes, once it is here.
fn once_here(header: Header) -> Likeness {
    let account = AccountId(1);
    let mut store = MailStore::new();
    let provider = Provider::Imap(fixture::servers());
    store.add_account(Account::new(account, provider, "me@home.example", "Me"), Vec::new()).unwrap();
    let inbox = RemoteMailbox::new(RemoteMailboxId::new("INBOX"), MailboxRole::Inbox, "INBOX");
    store.replace_mailboxes(account, vec![inbox]).unwrap();
    let name = header.reference.clone();
    let listed = ChangeSet { upserts: vec![header], ..ChangeSet::new(SyncScope::Account) };
    store.apply_changes(account, listed).unwrap();
    Likeness::of(store.message(store.message_named(account, &name).unwrap()).unwrap())
}

#[test]
fn a_message_is_alike_as_its_server_lists_it_and_as_it_is_here() {
    let odd = Header {
        cc: vec![Address::new("Nok", "nok@example.com"), Address::new("", "Fon@Example.com")],
        reply_to: vec![Address::new("Team", "team@example.com")],
        message_id: Some("  <A.b@Example.COM> ".to_owned()),
        in_reply_to: Some("<>".to_owned()),
        references: vec!["<one@example.com>".to_owned(), "two@example.com".to_owned()],
        thread_hint: Some("17a".to_owned()),
        ..header()
    };
    for header in [header(), odd] {
        assert_eq!(Likeness::of_header(&header), once_here(header));
    }
}

#[test]
fn what_may_change_of_a_message_leaves_it_alike_and_what_it_says_doesnt() {
    let one = header();
    let alike = Header {
        flags: Flags::SEEN,
        preview: "Otherwise".to_owned(),
        size: Some(7),
        reference: RemoteRef::new("9"),
        ..one.clone()
    };
    assert_eq!(Likeness::of_header(&one), Likeness::of_header(&alike));
    let others = [
        Header { subject: "Another".to_owned(), ..one.clone() },
        Header { message_id: None, ..one.clone() },
        Header { to: Vec::new(), cc: one.to.clone(), ..one.clone() },
        Header { received: Timestamp::UNIX_EPOCH, ..one.clone() },
    ];
    for other in others {
        assert_ne!(Likeness::of_header(&one), Likeness::of_header(&other), "{other:?}");
    }
    assert_ne!(Likeness::of_draft(&DraftId::new("a")), Likeness::of_draft(&DraftId::new("b")));
}
