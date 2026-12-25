use std::sync::Arc;

use super::*;
use crate::fixture::{self, PERSONAL, PERSONAL_DRAFTS, PERSONAL_INBOX, WORK, WORK_DRAFTS, WORK_INBOX};
use crate::outbox::Failure;
use crate::search::BodyHits;
use crate::store::outbox::tests::{filing, message_id, sending_from};
use crate::store::sync::tests as sync;
use crate::store::tests::{delete_forever, open_from, saved};
use crate::{
    Account, AccountId, Action, Address, Answer, Doubt, Header, MailIntent, Mailbox, MailboxId, OutboxId, Prefill,
    Provider, RemoteMailboxId, Scope, SearchQuery, ServerHits, SyncScope, TakenUp, TimeZone,
};

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(fixture::DAY0.as_second() + seconds).unwrap()
}

fn store() -> MailStore {
    let mut store = fixture::demo();
    store.take_changes();
    store
}

fn draft(store: &MailStore, id: &str) -> Draft {
    let mut draft = Draft::start(DraftId::new(id), &Prefill::default(), store.account(PERSONAL).unwrap());
    draft.to = "Ploy Srisuk <ploy@ore.example>, bob, carol@".to_owned();
    draft.bcc = "anan@example.org".to_owned();
    draft.subject = "Lunch".to_owned();
    draft.text.insert_str(0, "Friday at noon?\nAt the usual place.");
    draft
}

fn file(name: &str, data: &[u8]) -> OutgoingAttachment {
    OutgoingAttachment { name: name.to_owned(), mime_type: "text/plain".to_owned(), data: Arc::from(data) }
}

fn in_drafts(store: &MailStore) -> Vec<MessageId> {
    store.messages_in(Scope::Mailbox(PERSONAL_DRAFTS))
}

#[test]
fn a_saved_draft_is_filed_in_its_accounts_drafts() {
    let mut store = store();
    let before = in_drafts(&store);
    let id = store.save_draft(draft(&store, "D-1"), None, fixture::stamp(at(60))).unwrap();
    assert_eq!(in_drafts(&store), [&[id][..], &before].concat(), "the newest in Drafts");

    let message = store.message(id).unwrap();
    assert_eq!(message.from, Address::new("Nok Chaiyo", "nok@example.com").into());
    let to: Vec<&str> = message.to.iter().map(|a| a.email.as_str()).collect();
    assert_eq!(to, ["ploy@ore.example", "carol@"], "what names an address, as typed");
    assert_eq!(message.bcc, [Address::email("anan@example.org")].into());
    assert_eq!(message.subject, "Lunch");
    assert_eq!(message.preview, "Friday at noon? At the usual place.");
    assert_eq!(message.received, at(60));
    assert!(message.is_read() && message.flags.contains(Flags::DRAFT));
    assert_eq!(store.draft(id).map(|d| d.id.as_str()), Some("D-1"));
    assert_eq!(store.draft_message(&DraftId::new("D-1")), Some(id));

    let changes = store.take_changes();
    assert_eq!(changes.messages().map(|m| m.id).collect::<Vec<_>>(), [id]);
    assert_eq!(changes.draft(id).map(|d| d.subject.as_str()), Some("Lunch"));
    let body = changes.body(id).unwrap();
    assert_eq!(body.plain, "Friday at noon?\nAt the usual place.");
}

#[test]
fn a_draft_is_found_by_how_large_its_files_are_and_what_they_are_called() {
    let mut store = store();
    let video = Draft { files: vec![file("site-visit.mov", &vec![0; 3 << 20])], ..draft(&store, "D-1") };
    let id = store.save_draft(video, None, fixture::stamp(at(60))).unwrap();
    let find = |input: &str| {
        let (query, bodies) = (SearchQuery::parse(input), BodyHits::default());
        store.search(&query, Scope::AllMail, at(100), &TimeZone::UTC, &bodies, ServerHits::default())
    };
    assert_eq!(find("larger:2M in:drafts"), [id]);
    assert_eq!(find("site-visit in:drafts"), [id]);
    assert!(find("larger:4M in:drafts").is_empty());
}

#[test]
fn saving_again_files_the_same_message_as_it_now_stands() {
    let mut store = store();
    let mut written = draft(&store, "D-1");
    let id = store.save_draft(written.clone(), None, fixture::stamp(at(60))).unwrap();
    let count = in_drafts(&store).len();
    written.subject = "Lunch on Friday".to_owned();
    written.to = "ploy@ore.example".to_owned();
    assert_eq!(store.save_draft(written, None, fixture::stamp(at(120))), Ok(id));
    assert_eq!(in_drafts(&store).len(), count, "still one message");
    let message = store.message(id).unwrap();
    assert_eq!((message.subject.as_str(), message.received), ("Lunch on Friday", at(120)));
    assert_eq!(message.to, [Address::email("ploy@ore.example")].into());
    assert_eq!(store.draft(id).map(|d| d.subject.as_str()), Some("Lunch on Friday"));

    let other = store.save_draft(draft(&store, "D-2"), None, fixture::stamp(at(180))).unwrap();
    assert_ne!(other, id, "another draft is another message");
}

#[test]
fn a_draft_the_person_flagged_stays_flagged() {
    let mut store = store();
    let written = draft(&store, "D-1");
    let id = store.save_draft(written.clone(), None, fixture::stamp(at(60))).unwrap();
    store.apply(&MailIntent::new(Action::Flag(true), [id]), fixture::DAY0).unwrap();
    store.save_draft(written, None, fixture::stamp(at(120))).unwrap();
    assert!(store.message(id).unwrap().is_flagged());
}

#[test]
fn a_draft_snoozed_and_muted_is_so_still_once_saved_again() {
    let mut store = store();
    let mut written = draft(&store, "D-1");
    written.send_from(store.account(WORK).unwrap(), "nok@ore.example");
    let id = store.save_draft(written.clone(), None, fixture::stamp(at(60))).unwrap();
    let in_inbox = Action::Labels { add: vec![WORK_INBOX], remove: Vec::new() };
    for action in [Action::Mute(true), in_inbox, Action::Snooze { until: at(9_000) }] {
        store.apply(&MailIntent::new(action, [id]), at(70)).unwrap();
    }
    store.save_draft(written.clone(), None, fixture::stamp(at(120))).unwrap();
    assert_eq!((store.snoozed_until(id), store.is_muted(id)), (Some(at(9_000)), true));

    let mut moved = written;
    moved.send_from(store.account(PERSONAL).unwrap(), "nok@example.com");
    store.save_draft(moved, None, fixture::stamp(at(180))).unwrap();
    assert_eq!((store.snoozed_until(id), store.is_muted(id)), (None, false), "in another account, it is another");
}

#[test]
fn a_reply_draft_joins_the_conversation_it_answers() {
    let mut store = store();
    let original = store.messages_in(Scope::Mailbox(PERSONAL_INBOX))[0];
    let message = store.message(original).unwrap();
    let prefill = crate::compose::answer(&store, message, "", None, Answer::Reply, &jiff::tz::TimeZone::UTC).unwrap();
    let reply = Draft::start(DraftId::new("D-1"), &prefill, store.account(PERSONAL).unwrap());
    let id = store.save_draft(reply, None, fixture::stamp(at(60))).unwrap();
    assert!(store.conversation(original).contains(&id));
}

#[test]
fn a_file_passes_on_once_and_again_only_when_it_changes() {
    let mut store = store();
    let mut written = draft(&store, "D-1");
    written.files = vec![file("plan.txt", b"plan"), file("map\u{202E}gpj.exe", b"map")];
    let id = store.save_draft(written.clone(), None, fixture::stamp(at(60))).unwrap();
    let attachments = store.message(id).unwrap().attachments.listed();
    assert_eq!(attachments.iter().map(|a| a.part.as_str()).collect::<Vec<_>>(), ["1", "2"]);
    assert_eq!((attachments[0].name.as_str(), attachments[0].size), ("plan.txt", 4));
    assert_eq!(attachments[1].name, "mapgpj.exe", "names are cleaned as any file's");
    assert!(attachments[1].sent_as.is_some());
    let changes = store.take_changes();
    assert_eq!(
        changes.files().map(|(_, part, data)| (part, data)).collect::<Vec<_>>(),
        [("1", &b"plan"[..]), ("2", &b"map"[..])]
    );

    store.save_draft(written.clone(), None, fixture::stamp(at(120))).unwrap();
    assert_eq!(store.take_changes().files().count(), 0, "the same files aren't passed on again");

    written.files.remove(0);
    written.files.push(file("notes.txt", b"notes"));
    store.save_draft(written, None, fixture::stamp(at(180))).unwrap();
    let changes = store.take_changes();
    assert_eq!(
        changes.files().map(|(_, part, data)| (part, data)).collect::<Vec<_>>(),
        [("1", &b"map"[..]), ("2", &b"notes"[..])]
    );
    assert_eq!(changes.messages().next().map(|m| m.attachments.listed().len()), Some(2));
}

#[test]
fn a_discarded_draft_goes_for_good() {
    let mut store = store();
    let before = in_drafts(&store);
    let id = store.save_draft(draft(&store, "D-1"), None, fixture::stamp(at(60))).unwrap();
    store.take_changes();
    store.discard_draft(&DraftId::new("D-1"), None, at(240));
    assert_eq!(in_drafts(&store), before);
    assert_eq!((store.message(id), store.draft(id)), (None, None));
    let changes = store.take_changes();
    assert_eq!(changes.removed().collect::<Vec<_>>(), [id]);
    assert_eq!(changes.draft(id), None);

    let revision = store.revision();
    store.discard_draft(&DraftId::new("never saved"), None, at(240));
    assert_eq!(store.revision(), revision, "nothing to throw away");
}

#[test]
fn a_draft_taken_up_from_elsewhere_is_saved_in_its_place() {
    let mut store = store();
    let elsewhere = in_drafts(&store)[0];
    let message = store.message(elsewhere).unwrap();
    let account = store.account(message.account).unwrap();
    let said = TakenUp { text: "Friday works! 12:00?".to_owned(), ..TakenUp::default() };
    let mut taken = Draft::take_up(DraftId::new("D-1"), message, account, said, Vec::new());
    taken.text.push_str(" Or 12:30.");
    assert_eq!(store.save_draft(taken.clone(), Some(elsewhere), fixture::stamp(at(60))), Ok(elsewhere), "in its place");
    assert_eq!(in_drafts(&store), [elsewhere], "the one message, never a copy");
    assert_eq!(store.message(elsewhere).map(|m| m.preview.as_str()), Some("Friday works! 12:00? Or 12:30."));
    assert_eq!(store.draft(elsewhere), Some(&taken));
    let changes = store.take_changes();
    assert_eq!(changes.body(elsewhere).map(|b| b.plain.as_str()), Some("Friday works! 12:00? Or 12:30."));

    // A message that is no draft written elsewhere is never written over.
    let inbox = store.messages_in(Scope::Mailbox(PERSONAL_INBOX))[0];
    let other = store.save_draft(draft(&store, "D-2"), Some(inbox), fixture::stamp(at(120))).unwrap();
    assert_ne!(other, inbox);
    assert!(store.message(inbox).is_some_and(|m| m.is_filed_in(PERSONAL_INBOX)));
    let third = store.save_draft(draft(&store, "D-3"), Some(elsewhere), fixture::stamp(at(180))).unwrap();
    assert_ne!(third, elsewhere, "nor one Ore keeps a draft of");
}

#[test]
fn discarding_a_draft_taken_up_from_elsewhere_deletes_it() {
    let mut store = store();
    let elsewhere = in_drafts(&store)[0];
    store.discard_draft(&DraftId::new("never saved"), Some(elsewhere), at(240));
    assert!(store.message(elsewhere).is_none());
    assert_eq!(store.take_changes().removed().collect::<Vec<_>>(), [elsewhere]);

    let inbox = store.messages_in(Scope::Mailbox(PERSONAL_INBOX))[0];
    store.discard_draft(&DraftId::new("never saved"), Some(inbox), at(240));
    assert!(store.message(inbox).is_some(), "a message that is no draft stays");
}

#[test]
fn a_draft_is_what_is_filed_in_drafts_written_here_or_elsewhere() {
    let mut store = store();
    let elsewhere = in_drafts(&store)[0];
    let here = store.save_draft(draft(&store, "D-1"), None, fixture::stamp(at(60))).unwrap();
    let inbox = store.messages_in(Scope::Mailbox(PERSONAL_INBOX))[0];
    assert!(store.is_draft(elsewhere) && store.is_draft(here));
    assert!(!store.is_draft(inbox));
    assert!(!store.is_draft(MessageId(999_999)));

    store.apply(&MailIntent::one(Action::Trash, here), fixture::DAY0).unwrap();
    assert!(!store.is_draft(here), "thrown away, it is no longer gone on with");

    let labeled = store.messages_in(Scope::Mailbox(WORK_DRAFTS))[0];
    assert!(store.is_draft(labeled));
    store.apply(&MailIntent::one(Action::Trash, labeled), fixture::DAY0).unwrap();
    assert!(!store.is_draft(labeled), "though Gmail keeps it a draft there");
}

#[test]
fn deleting_a_drafts_message_forever_forgets_the_draft() {
    let mut store = store();
    let id = store.save_draft(draft(&store, "D-1"), None, fixture::stamp(at(60))).unwrap();
    delete_forever(&mut store, &[id], fixture::DAY0);
    assert_eq!(store.draft_message(&DraftId::new("D-1")), None);
}

#[test]
fn an_account_without_drafts_saves_none() {
    let mut store = MailStore::new();
    let account = Account::new(AccountId(9), Provider::Imap(crate::fixture::servers()), "me@x.example", "Me");
    let inbox = Mailbox::new(MailboxId(90), account.id, MailboxRole::Inbox, "INBOX");
    store.add_account(account.clone(), vec![inbox]).unwrap();
    let revision = store.revision();
    let written = Draft::start(DraftId::new("D-1"), &Prefill::default(), &account);
    let refused = store.save_draft(written.clone(), None, fixture::stamp(at(0)));
    assert_eq!(refused, Err(StoreError::NoMailboxWithRole { account: account.id, role: MailboxRole::Drafts }));
    assert_eq!(store.revision(), revision);
    let stranger = Draft { account: AccountId(7), ..written };
    assert_eq!(store.save_draft(stranger, None, fixture::stamp(at(0))), Err(StoreError::UnknownAccount(AccountId(7))));
}

#[test]
fn drafts_come_back_with_the_store() {
    let mut store = MailStore::new();
    let fixture = fixture::demo();
    for account in fixture.accounts() {
        store.add_account(account.clone(), fixture.mailboxes_of(account.id).cloned().collect()).unwrap();
    }
    let written = draft(&store, "D-1");
    let id = store.save_draft(written.clone(), None, fixture::stamp(at(60))).unwrap();
    let kept = saved(&store.take_changes());
    let restored = open_from(kept.clone()).unwrap();
    assert_eq!(restored.draft(id), Some(&written));
    assert_eq!(restored.message(id).map(|m| &m.subject), store.message(id).map(|m| &m.subject));

    let mut orphan = kept;
    orphan.beside.drafts = vec![(MessageId(999), written)];
    assert_eq!(open_from(orphan).err(), Some(StoreError::UnknownMessage(MessageId(999))));
}

/// A message whose server never said that it took it, and the Message-ID it went under.
fn may_have_gone() -> (MailStore, OutboxId, String) {
    let mut store = filing();
    let id = sending_from(&mut store, sync::HOME);
    unanswered(&mut store, id, 6);
    let sent_as = message_id(&store, id);
    (store, id, sent_as)
}

/// The connection of message `id`, on its way, is lost at `seconds`.
fn unanswered(store: &mut MailStore, id: OutboxId, seconds: i64) {
    assert!(store.not_delivered(id, Failure::Uncertain("The connection was lost.".to_owned()), at(seconds)));
    assert!(store.queued(id).unwrap().phase.maybe_sent());
}

#[test]
fn a_draft_taken_out_of_the_outbox_says_so_where_it_may_have_gone() {
    let (mut store, id, sent_as) = may_have_gone();
    let draft = store.withdraw(id).unwrap();
    assert_eq!(draft.maybe_sent_as, [&*sent_as]);
    assert_eq!(draft.doubts(store.account(sync::HOME).unwrap()).next(), Some(Doubt::MaybeSent));
    assert_eq!(store.sent_before(&draft), None, "no copy of it turned up");

    // Sent again to no answer, it may have gone twice.
    let again = store.queue(draft, fixture::stamp(at(60)), at(60)).unwrap();
    assert_eq!(store.ask_due(at(60)), [again]);
    unanswered(&mut store, again, 61);
    let queued = store.queued(again).unwrap();
    let second = queued.message_id(store.account(sync::HOME).unwrap());
    assert_eq!(store.withdraw(again).unwrap().maybe_sent_as, [sent_as, second]);
}

#[test]
fn a_draft_taken_out_of_the_outbox_that_never_went_says_nothing() {
    let (mut store, id, _) = may_have_gone();
    let draft = store.withdraw(id).unwrap();
    let scheduled = store.schedule(Draft { maybe_sent_as: Vec::new(), ..draft }, fixture::stamp(at(9)), at(3600));
    assert!(store.withdraw(scheduled.unwrap()).unwrap().maybe_sent_as.is_empty());
}

/// The server lists `header` in `mailbox`.
fn lists(store: &mut MailStore, mailbox: &str, header: Header) {
    let scope = SyncScope::Mailbox(RemoteMailboxId::new(mailbox));
    store.apply_changes(sync::HOME, sync::upserts(scope, vec![header])).unwrap();
}

#[test]
fn a_draft_is_known_to_have_gone_once_its_copy_is_in_sent() {
    // Under the Message-ID it went under, or, as Gmail sends some, under one of the server's own that says which
    // that was: known by it as long as the draft is, once that is saved.
    for renamed in [false, true] {
        let (mut store, id, sent_as) = may_have_gone();
        let draft = store.withdraw(id).unwrap();
        let filed = store.save_draft(draft.clone(), None, fixture::stamp(at(8))).unwrap();
        lists(&mut store, "INBOX", Header { message_id: Some(sent_as.clone()), ..sync::header("1", &["INBOX"], 6) });
        assert_eq!(store.sent_before(&draft), None, "one that came back is no copy its server kept");

        let (message_id, original_message_id) = match renamed {
            true => ("<CAabc@mail.gmail.com>".to_owned(), Some(sent_as)),
            false => (format!("<{sent_as}>"), None),
        };
        let copy = Header { message_id: Some(message_id), original_message_id, ..sync::header("2", &["Sent"], 6) };
        lists(&mut store, "Sent", copy);
        let copy = sync::named(&store, sync::HOME, "2");
        assert_eq!(store.sent_before(&draft), Some(copy), "renamed: {renamed}, as a composer holds it");
        let kept = store.draft(filed).unwrap().clone();
        assert_eq!(kept.maybe_sent_as.iter().any(|id| id == "CAabc@mail.gmail.com"), renamed, "as it is kept");
        assert_eq!(store.sent_before(&kept), Some(copy));
    }
}
