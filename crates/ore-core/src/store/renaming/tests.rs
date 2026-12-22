use jiff::tz::TimeZone;

use crate::store::outbox::tests::{filing, sending_from};
use crate::store::standing_in::tests::{OURS, gmails, kept};
use crate::store::sync::tests::{WORK, at, named, upserts, work_listing};
use crate::{
    Answer, Draft, DraftId, MailStore, MailboxRole, MessageId, Prefill, RemoteMailbox, RemoteMailboxId, SyncScope,
    fixture,
};

/// What Gmail names the message it sent.
const GMAILS: &str = "CAabc@mail.gmail.com";

/// WORK with drafts kept on its server, and a message it sent filed until Gmail's copy comes.
fn sent() -> (MailStore, MessageId) {
    let mut store = filing();
    let mut listing = work_listing();
    for (remote, role) in [("DRAFT", MailboxRole::Drafts), ("SENT", MailboxRole::Sent)] {
        listing.push(RemoteMailbox::new(RemoteMailboxId::new(remote), role, remote));
    }
    store.replace_mailboxes(WORK, listing).unwrap();
    let id = sending_from(&mut store, WORK);
    let stand_in = store.delivered(id, &kept(), at(6)).unwrap();
    store.take_changes();
    (store, stand_in)
}

/// A follow-up to `message`, begun as `id`.
fn follow_up(store: &MailStore, message: MessageId, id: &str) -> Draft {
    let original = store.message(message).unwrap();
    let prefill: Prefill = crate::compose::answer(store, original, "", None, Answer::Reply, &TimeZone::UTC).unwrap();
    let draft = Draft::start(DraftId::new(id), &prefill, store.account(WORK).unwrap());
    assert_eq!(names(&draft), (Some(OURS), vec![OURS]));
    draft
}

fn names(draft: &Draft) -> (Option<&str>, Vec<&str>) {
    (draft.in_reply_to.as_deref(), draft.references.iter().map(String::as_str).collect())
}

#[test]
fn an_answer_begun_before_the_servers_copy_came_names_it_as_everyone_has_it() {
    let (mut store, stand_in) = sent();
    let (open, waiting) = (follow_up(&store, stand_in, "D-1"), follow_up(&store, stand_in, "D-2"));
    let filed = store.save_draft(open.clone(), None, fixture::stamp(at(7))).unwrap();
    let queued = store.queue(waiting, fixture::stamp(at(8)), at(90)).unwrap();
    store.take_changes();

    store.apply_changes(WORK, upserts(SyncScope::Account, vec![gmails(&["SENT"])])).unwrap();
    let copy = named(&store, WORK, "sent-1");
    let renamed = (Some(GMAILS), vec![GMAILS]);
    assert_eq!(names(store.draft(filed).unwrap()), renamed);
    assert_eq!(names(&store.queued(queued).unwrap().draft), renamed);
    assert_eq!(store.conversation(copy), [copy, filed], "the draft is in the conversation still");
    let changes = store.take_changes();
    assert_eq!(names(changes.draft(filed).unwrap()), renamed, "kept so on the disk");
    let on_disk: Vec<_> = changes.queued().map(|queued| names(&queued.draft)).collect();
    assert_eq!(on_disk, std::slice::from_ref(&renamed));

    // The composer holds the draft as it opened it, and saves and sends that.
    store.save_draft(open.clone(), None, fixture::stamp(at(20))).unwrap();
    assert_eq!(names(store.draft(filed).unwrap()), renamed);
    assert_eq!(store.conversation(copy), [copy, filed]);
    let sent = store.queue(open, fixture::stamp(at(30)), at(90)).unwrap();
    assert_eq!(names(&store.queued(sent).unwrap().draft), renamed);
}
