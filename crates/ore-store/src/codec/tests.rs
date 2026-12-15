use ore_core::{Category, Directory, Flags, MailboxRole, Organization, Provider, RemoteMailboxId, Security, SyncScope};

use super::*;

#[test]
fn lists_read_back_as_written() {
    let cases: [&[&str]; 6] =
        [&[], &[""], &["", ""], &["Projects", "2026"], &["a\\b", "line\nbreak", "\\n"], &["ประชุม", "\\"]];
    for case in cases {
        let items_in: Vec<String> = case.iter().map(|item| (*item).to_owned()).collect();
        assert_eq!(items(&list(&items_in)).unwrap(), items_in, "{case:?}");
    }
    assert_ne!(list(&[]), list(&[String::new()]), "no items isn't one empty item");
}

#[test]
fn a_list_written_otherwise_is_corrupt() {
    for column in ["a", "a\\x\n", "a\\"] {
        assert!(matches!(items(column), Err(Error::Corrupt(_))), "{column:?}");
    }
}

#[test]
fn every_kind_reads_back_by_its_name() {
    fn round_trip<T: Tagged + PartialEq + std::fmt::Debug>(values: &[T]) {
        for value in values {
            assert_eq!(tagged::<T>(value.tag()).ok().as_ref(), Some(value));
        }
        assert!(matches!(tagged::<T>("unheard-of"), Err(Error::Corrupt(_))));
    }
    round_trip(&[Security::Tls, Security::StartTls]);
    round_trip(&[Organization::Folders, Organization::Labels]);
    round_trip(&[
        MailboxRole::Inbox,
        MailboxRole::Flagged,
        MailboxRole::Important,
        MailboxRole::Drafts,
        MailboxRole::Sent,
        MailboxRole::Archive,
        MailboxRole::AllMail,
        MailboxRole::Junk,
        MailboxRole::Trash,
        MailboxRole::Custom,
    ]);
    round_trip(&Category::ALL);
}

#[test]
fn every_address_field_reads_back_by_its_code() {
    for field in [Field::From, Field::To, Field::Cc, Field::Bcc, Field::ReplyTo] {
        assert_eq!(Field::from_code(field.code()).unwrap(), field);
    }
    assert!(matches!(Field::from_code(5), Err(Error::Corrupt(_))));
}

#[test]
fn ids_and_dates_keep_their_range() {
    assert_eq!(key(7).unwrap(), 7);
    assert!(key(u64::MAX).is_err());
    assert!(id(-1).is_err());
    let at = Timestamp::from_second(1_796_428_800).unwrap();
    assert_eq!(timestamp(micros(at)).unwrap(), at);
    let last = Timestamp::from_second(Timestamp::MAX.as_second()).unwrap();
    assert_eq!(timestamp(micros(last)).unwrap(), last);
    let first = Timestamp::from_second(Timestamp::MIN.as_second()).unwrap();
    assert_eq!(timestamp(micros(first)).unwrap(), first);
    assert!(timestamp(i64::MAX).is_err());
}

#[test]
fn scopes_read_back_as_written_and_nothing_else_does() {
    let scopes = [
        SyncScope::Account,
        SyncScope::Mailbox(RemoteMailboxId::new("INBOX")),
        SyncScope::Mailbox(RemoteMailboxId::new("account")),
        SyncScope::Mailbox(RemoteMailboxId::new("")),
        SyncScope::Mailbox(RemoteMailboxId::new("Projects/ประชุม:2026")),
    ];
    for scope in scopes {
        assert_eq!(scope_of(&super::scope(&scope)).unwrap(), scope);
    }
    for column in ["", "Account", "mailbox", "folder:INBOX"] {
        assert!(matches!(scope_of(column), Err(Error::Corrupt(_))), "{column:?}");
    }
}

#[test]
fn flags_no_ore_sets_are_corrupt() {
    assert_eq!(flags(Flags::SEEN.union(Flags::DRAFT).bits()).unwrap(), Flags::SEEN | Flags::DRAFT);
    assert!(matches!(flags(1 << 7), Err(Error::Corrupt(_))));
}

#[test]
fn a_provider_reads_back_with_the_servers_kept_for_it() {
    let servers = ore_core::fixture::servers();
    let providers = [
        Provider::Demo,
        Provider::Icloud(servers.clone()),
        Provider::Imap(servers.clone()),
        Provider::Gmail,
        Provider::GmailImap(servers.clone()),
        Provider::Microsoft(Directory::Personal),
        Provider::Microsoft(Directory::Organization),
    ];
    for written in providers {
        let read = provider(provider_tag(&written), written.servers().cloned()).unwrap();
        assert_eq!(read, written);
    }
}

#[test]
fn a_provider_without_the_servers_it_needs_or_with_some_it_doesnt_is_corrupt() {
    let servers = ore_core::fixture::servers();
    assert!(matches!(provider("imap", None), Err(Error::Corrupt(_))));
    assert!(matches!(provider("icloud", None), Err(Error::Corrupt(_))));
    assert!(matches!(provider("gmail-imap", None), Err(Error::Corrupt(_))));
    assert!(matches!(provider("gmail", Some(servers.clone())), Err(Error::Corrupt(_))));
    assert!(matches!(provider("microsoft-personal", Some(servers.clone())), Err(Error::Corrupt(_))));
    assert!(matches!(provider("pager", Some(servers)), Err(Error::Corrupt(_))));
    assert!(matches!(provider("pager", None), Err(Error::Corrupt(_))));
}
