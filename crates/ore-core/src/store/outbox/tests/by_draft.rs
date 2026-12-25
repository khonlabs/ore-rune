//! Mail of an account whose server sends the drafts it keeps (Outlook): put together there, sent by
//! its name, and settled by it, with every sync that lists the draft or its copy on the way.

use super::{at, lost, message_id, phase, sending_from};
use crate::outbox::{Earlier, Failed, Failure, Left, Look, Unclear};
use crate::store::sync::tests::{HOME, header, home_listing, mailbox, name, named, reference, upserts};
use crate::{
    Account, AccountId, ChangeSet, Directory, DraftId, Flags, Header, MailStore, MailboxRole, MessageId, OutboxId,
    Outcome, Phase, Provider, Receipt, RemoteMailbox, Scope, SyncScope,
};

/// HOME, an Outlook account, with every folder a message goes through, nothing to save.
pub(in crate::store) fn outlook() -> MailStore {
    let mut store = MailStore::new();
    let account = Account::new(HOME, Provider::Microsoft(Directory::Organization), "me@home.example", "Me");
    store.add_account(account, Vec::new()).unwrap();
    let mut listing = home_listing();
    listing.push(RemoteMailbox::new(name("Sent"), MailboxRole::Sent, "Sent"));
    store.replace_mailboxes(HOME, listing).unwrap();
    store.take_changes();
    store
}

/// A message on its way at 5 as its server's draft `D1`.
pub(in crate::store) fn sending_draft(store: &mut MailStore) -> OutboxId {
    let id = sending_from(store, HOME);
    assert!(store.prepared(id, reference("D1"), at(5)));
    store.take_changes();
    id
}

/// What Outlook lists as `remote` in `folder`: message `id` as it was put together, a draft while it is
/// in Drafts.
fn listed_as(store: &MailStore, id: OutboxId, remote: &str, folder: &str) -> Header {
    Header {
        subject: "Lunch".to_owned(),
        flags: if folder == "Drafts" { Flags::DRAFT.union(Flags::SEEN) } else { Flags::SEEN },
        message_id: Some(message_id(store, id)),
        size: Some(900),
        ..header(remote, &[folder], 6)
    }
}

fn lists(store: &mut MailStore, folder: &str, headers: Vec<Header>) {
    store.apply_changes(HOME, upserts(SyncScope::Mailbox(name(folder)), headers)).unwrap();
}

fn filed_in(store: &MailStore, folder: &str) -> Vec<MessageId> {
    store.messages_in(Scope::Mailbox(mailbox(store, HOME, folder)))
}

fn taken(id: &str) -> Receipt {
    Receipt { message_id: id.to_owned(), kept_as: Some(reference("D1")) }
}

/// `store` as it is once Ore opens again.
fn reopened(store: &MailStore) -> MailStore {
    let mut whole = store.clone();
    whole.journal.accounts.insert(HOME);
    whole.journal.messages.extend(store.messages.keys().copied());
    whole.journal.outbox.extend(store.outbox.keys().chain(store.leftovers.keys()).copied());
    crate::store::tests::open_from(crate::store::tests::saved(&whole.take_changes())).unwrap()
}

#[test]
fn a_message_is_put_together_before_it_is_on_its_way_by_its_servers_name() {
    let mut store = outlook();
    let id = sending_from(&mut store, HOME);
    assert_eq!(phase(&store, id), Phase::Preparing { tries: 1, earlier: Earlier::Unsent, left: Left::Nothing });
    assert!(store.prepared(id, reference("D1"), at(5)));
    assert_eq!(phase(&store, id), Phase::Sending { tries: 1, maybe_sent: false, name: Some(reference("D1")) });
    let kept: Vec<_> = store.take_changes().queued().map(|queued| queued.phase.name().cloned()).collect();
    assert_eq!(kept, [Some(reference("D1"))], "for the disk, before its server is asked to send it");
    assert!(!store.prepared(id, reference("D2"), at(6)), "sent once");
}

#[test]
fn a_draft_a_message_is_sent_as_is_never_one_of_the_persons() {
    let mut store = outlook();
    let id = sending_from(&mut store, HOME);
    let draft = listed_as(&store, id, "D1", "Drafts");
    let renamed = Header { message_id: Some("<other@outlook.com>".to_owned()), ..draft.clone() };

    lists(&mut store, "Drafts", vec![draft.clone()]);
    assert!(filed_in(&store, "Drafts").is_empty(), "known by its Message-ID before its name comes");
    lists(&mut store, "Drafts", vec![renamed.clone()]);
    assert_eq!(filed_in(&store, "Drafts").len(), 1, "renamed by its server, nothing tells it yet");
    assert!(store.prepared(id, reference("D1"), at(6)));
    assert!(filed_in(&store, "Drafts").is_empty(), "its name does");
    lists(&mut store, "Drafts", vec![renamed.clone()]);
    assert!(filed_in(&store, "Drafts").is_empty());

    lost(&mut store, id);
    lists(&mut store, "Drafts", vec![renamed.clone()]);
    assert!(filed_in(&store, "Drafts").is_empty());
    assert!(matches!(phase(&store, id), Phase::Settling { .. }), "a draft yet, it hasn’t gone");

    let another = Header { reference: reference("D7"), ..header("D7", &["Drafts"], 7) };
    lists(&mut store, "Drafts", vec![another]);
    assert_eq!(filed_in(&store, "Drafts"), [named(&store, HOME, "D7")], "what the person wrote elsewhere is");
}

#[test]
fn a_message_that_may_have_gone_went_once_its_server_lists_it_as_no_draft() {
    // Filed in Sent, or anywhere else, as a rule of the person's or their phone has it by now.
    for folder in ["Sent", "Archive"] {
        let mut store = outlook();
        let id = sending_draft(&mut store);
        lost(&mut store, id);
        let copy = listed_as(&store, id, "D1", folder);
        lists(&mut store, folder, vec![Header { message_id: Some("<other@outlook.com>".to_owned()), ..copy }]);
        assert_eq!(store.outbox().count(), 0, "{folder}");
        assert_eq!(filed_in(&store, folder), [named(&store, HOME, "D1")], "there once");
        assert_eq!(store.leftovers().count(), 0, "nothing to take away");
        assert_eq!(store.outbox_due(), None);
    }
}

#[test]
fn a_stand_in_stays_while_its_server_has_a_draft_yet_or_nothing() {
    let mut store = outlook();
    let id = sending_draft(&mut store);
    let draft = listed_as(&store, id, "D1", "Drafts");
    let sent = store.delivered(id, &taken("abc@home.example"), at(6)).unwrap();

    lists(&mut store, "Drafts", vec![draft]);
    let moved = |folder| ChangeSet {
        placements: vec![(reference("D1"), vec![name(folder)])],
        ..ChangeSet::new(SyncScope::Mailbox(name("Sent")))
    };
    store.apply_changes(HOME, moved("Drafts")).unwrap();
    assert_eq!((filed_in(&store, "Sent"), filed_in(&store, "Drafts").len()), (vec![sent], 0), "it went");

    let gone = || ChangeSet { vanished: vec![reference("D1")], ..ChangeSet::new(SyncScope::Mailbox(name("Sent"))) };
    store.apply_changes(HOME, gone()).unwrap();
    assert_eq!(filed_in(&store, "Sent"), [sent], "its server has yet to show it");
    assert!(store.sync_state(HOME, &SyncScope::Mailbox(name("Sent"))).wants(&reference("D1")));

    // Asked again once it has had its time, it says for good.
    assert!(store.claim_doubtful(HOME, at(60)).is_empty(), "not before");
    assert_eq!(store.claim_doubtful(HOME, at(700)), [reference("D1")]);
    store.apply_changes(HOME, gone()).unwrap();
    store.answer_doubtful(HOME, &[reference("D1")], &Outcome::Done { renamed: Vec::new() }, at(700));
    assert!(filed_in(&store, "Sent").is_empty(), "deleted from another device, say");
}

#[test]
fn a_stand_in_gives_way_to_its_servers_copy_whatever_message_id_that_has() {
    for theirs in [None, Some("<other@outlook.com>")] {
        let mut store = outlook();
        let id = sending_draft(&mut store);
        let copy = listed_as(&store, id, "D1", "Sent");
        let ours = message_id(&store, id);
        let stand_in = store.delivered(id, &taken(&ours), at(6)).unwrap();
        let copy = Header { message_id: theirs.map(str::to_owned).or(copy.message_id.clone()), ..copy };
        lists(&mut store, "Sent", vec![copy]);
        let kept = named(&store, HOME, "D1");
        assert_eq!(filed_in(&store, "Sent"), [kept], "once");
        assert_eq!(store.message(kept).unwrap().size, Some(900), "as its server has it");
        assert_eq!(store.goes_on_as(stand_in), kept);
    }
}

#[test]
fn a_stand_in_gives_way_to_a_copy_its_server_filed_under_another_name() {
    let mut store = outlook();
    let id = sending_draft(&mut store);
    let copy = listed_as(&store, id, "S1", "Sent");
    let ours = message_id(&store, id);
    store.delivered(id, &taken(&ours), at(6)).unwrap();
    lists(&mut store, "Sent", vec![copy]);
    assert_eq!(filed_in(&store, "Sent"), [named(&store, HOME, "S1")], "once");
    assert_eq!(store.message_named(HOME, &reference("D1")), None);
}

#[test]
fn a_message_found_to_have_gone_as_another_is_put_together_isnt_sent_twice() {
    let mut store = outlook();
    let id = sending_draft(&mut store);
    lost(&mut store, id);
    for now in [11, 26, 71, 206, 611] {
        assert_eq!(store.ask_due(at(now)), [id]);
        assert!(store.not_settled(id, Look::Unclear(Unclear::Nothing), at(now)));
    }
    assert!(matches!(phase(&store, id), Phase::Unsent { maybe_sent: true, .. }), "{:?}", phase(&store, id));
    let copy = listed_as(&store, id, "D1", "Sent");
    assert!(store.send_now(id, at(700)), "the person sends it again");
    assert_eq!(store.ask_due(at(700)), [id]);

    lists(&mut store, "Sent", vec![copy]);
    assert_eq!(store.outbox().count(), 0, "it had gone");
    assert_eq!((store.awaited_from(id), store.outbox_due()), (Some(HOME), None), "its server has yet to answer");
    assert_eq!(store.ask_due(at(701)), []);
    assert!(!store.prepared(id, reference("D2"), at(701)), "the other doesn’t go");
    assert_eq!(store.leftover(id).unwrap().left, Left::Spoiled(reference("D2")), "and is taken away");
    assert_eq!(store.ask_due(at(701)), [id]);
    store.cleared(id);
    assert_eq!((store.leftovers().count(), store.outbox_due()), (0, None));
}

#[test]
fn what_was_under_way_as_ore_closed_goes_on_by_itself() {
    let mut store = outlook();
    let id = sending_from(&mut store, HOME);
    let mut half_made = reopened(&store);
    assert_eq!(half_made.ask_due(at(100)), [id], "it hadn’t gone");
    assert_eq!(phase(&half_made, id), Phase::Preparing { tries: 2, earlier: Earlier::Unsent, left: Left::Unnamed });

    assert!(store.prepared(id, reference("D1"), at(5)));
    let mut sent = reopened(&store);
    assert_eq!(sent.ask_due(at(100)), [id], "its server is asked what became of it");
    assert!(matches!(phase(&sent, id), Phase::Settling { .. }));
    let sent = reopened(&sent);
    assert_eq!(phase(&sent, id).due(), Some(at(100)), "and again should Ore close before it says");
}

#[test]
fn a_message_withdrawn_leaves_its_draft_to_be_taken_away_and_out_of_drafts_meanwhile() {
    let mut store = outlook();
    let id = sending_draft(&mut store);
    let draft = listed_as(&store, id, "D1", "Drafts");
    store.not_delivered(id, Failure::Later("No connection.".to_owned()), at(6));
    assert_eq!(store.withdraw(id).unwrap().id, DraftId::new("D-9"));

    let leftover = store.leftover(id).unwrap();
    assert_eq!((&leftover.left, leftover.account), (&Left::Ready(reference("D1")), HOME as AccountId));
    lists(&mut store, "Drafts", vec![draft]);
    assert!(filed_in(&store, "Drafts").is_empty(), "never one of the person’s");
}

#[test]
fn a_try_that_failed_says_what_it_left() {
    let mut store = outlook();
    let id = sending_from(&mut store, HOME);
    let half_made = Failed {
        why: Failure::Later("The connection was lost.".to_owned()),
        left: Some(Left::Spoiled(reference("D1"))),
    };
    assert!(store.not_delivered(id, half_made, at(6)));
    assert_eq!(phase(&store, id).name(), Some(&reference("D1")));
    assert_eq!(store.ask_due(at(21)), [id]);
    let again = Phase::Preparing { tries: 2, earlier: Earlier::Unsent, left: Left::Spoiled(reference("D1")) };
    assert_eq!(phase(&store, id), again, "that goes first");
}
