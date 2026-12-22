use ore_core::{AccountId, Change, Flags, MessageId, OutgoingMessage, RemoteMailboxId, RemoteRef};
use ore_ui::format;

use super::*;
use crate::app::stamp;

const HOME: AccountId = AccountId(1);

fn no(why: &str) -> ServerError {
    ServerError::Refused(why.to_owned())
}

fn unread() -> ServerError {
    ServerError::Garbled("Its answer made no sense.".to_owned())
}

/// What the person is told of `calls`, each asking `work` of the message its name says.
fn calls(calls: &[(&Work, &str, ServerError)]) -> Vec<String> {
    let call = |work: &Work, name: &str| Call {
        account: HOME,
        work: work.clone(),
        references: vec![RemoteRef::new(name)],
        tries: 1,
    };
    let calls = calls.iter().map(|(work, name, why)| (call(work, name), why.clone())).collect();
    Refused { calls, drafts: Vec::new() }.told("Home").collect()
}

/// What the person is told of drafts about `subjects`, all kept from the server for `why`.
fn drafts(subjects: &[&str], why: &ServerError) -> Vec<String> {
    let save = |subject: &&str| DraftSave {
        account: HOME,
        message: MessageId(1),
        copy: OutgoingMessage { subject: (*subject).to_owned(), ..OutgoingMessage::default() },
        stamp: stamp(format::now()),
        mailbox: RemoteMailboxId::new("Drafts"),
        flags: Flags::DRAFT,
        replacing: None,
        tries: 1,
    };
    let drafts = subjects.iter().map(|subject| (save(subject), why.clone())).collect();
    Refused { calls: Vec::new(), drafts }.told("Home").collect()
}

fn read() -> Work {
    Work::Change(Change { set: Flags::SEEN, clear: Flags::empty(), refile: None })
}

#[test]
fn changes_a_server_refused_are_told_with_how_many_messages_they_were_to() {
    assert_eq!(calls(&[]), Vec::<String>::new());
    let (read, delete) = (read(), Work::DeleteForever);
    assert_eq!(
        calls(&[(&read, "m1", no("Not that one.")), (&delete, "m2", no("Nor that."))]),
        ["Home refused your changes to 2 messages, so they’re undone. Not that one."]
    );
    assert_eq!(
        calls(&[(&delete, "m1", no("It stays."))]),
        ["Home refused to delete a message for good, so it’s back. It stays."]
    );
}

#[test]
fn what_no_answer_ore_could_read_came_to_is_told_apart_from_a_refusal() {
    let (read, delete) = (read(), Work::DeleteForever);
    assert_eq!(
        calls(&[(&read, "m1", unread()), (&read, "m2", no("Not that one."))]),
        [
            "Home refused your change to a message, so it’s undone. Not that one.",
            "Ore couldn’t tell whether Home took your change to a message, so it’s undone here. Its answer made no sense.",
        ]
    );
    assert_eq!(
        calls(&[(&delete, "m1", unread())]),
        ["Ore couldn’t tell whether Home deleted a message for good, so it’s back. Its answer made no sense."]
    );
    assert_eq!(
        drafts(&["Plans"], &unread()),
        [
            "Ore couldn’t tell whether Home kept your draft “Plans”, so it waits in the Outbox. Its answer made no sense."
        ]
    );
}

#[test]
fn drafts_a_server_wont_keep_are_told_by_subject_or_by_count() {
    let full = no("It’s full.");
    assert_eq!(drafts(&[" "], &full), ["Home refused to keep your draft, so it waits in the Outbox. It’s full."]);
    assert_eq!(
        drafts(&["Plans", "Lunch"], &full),
        ["Home refused to keep 2 of your drafts, so they wait in the Outbox. It’s full."]
    );
}
