use crate::fixture::{self, PERSONAL};
use crate::store::sync::tests::{
    HOME, at, header, home_listing, listed, mailbox, name, named, reference, store, upserts,
};
use crate::store::tests::saved;
use crate::{
    Account, AccountId, Action, Applied, Call, Change, ChangeSet, Directory, Draft, DraftId, DraftSave, Flags, Header,
    MailIntent, MailStore, Mailbox, MailboxId, MailboxRole, MessageId, Prefill, Provider, SaveOutcome, ServerCopy,
    Stage, Stamp, SyncScope, Upload, Work,
};

fn draft(store: &MailStore, text: &str) -> Draft {
    let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(HOME).unwrap());
    draft.to = "Ploy <ploy@example.com>, bob".to_owned();
    draft.subject = "Lunch".to_owned();
    draft.text = text.to_owned();
    draft
}

fn stamp(seconds: i64) -> Stamp {
    fixture::stamp(at(seconds))
}

/// HOME's draft saved at `seconds`, saying `text`.
fn save(store: &mut MailStore, text: &str, seconds: i64) -> MessageId {
    store.save_draft(draft(store, text), None, stamp(seconds)).unwrap()
}

/// HOME an Outlook account, which changes a draft in place, under the name it has.
fn outlook() -> MailStore {
    let mut store = MailStore::new();
    let account = Account::new(HOME, Provider::Microsoft(Directory::Personal), "me@home.example", "Me");
    store.add_account(account, Vec::new()).unwrap();
    store.replace_mailboxes(HOME, home_listing()).unwrap();
    store
}

/// The one draft HOME has to upload at `seconds`.
fn claim(store: &mut MailStore, seconds: i64) -> DraftSave {
    let mut saves = store.claim_saves(HOME, at(seconds));
    assert_eq!(saves.len(), 1, "one upload due: {saves:?}");
    saves.remove(0)
}

/// `save` answered at `seconds` with its copy saved as `remote`.
fn saved_as(store: &mut MailStore, save: &DraftSave, remote: &str, seconds: i64) {
    store.answer_save(save, SaveOutcome::Saved(reference(remote)), at(seconds));
}

/// The copy in HOME's Drafts its server calls `remote`, of draft `id` when it is one.
fn copy_in_drafts(remote: &str, draft: Option<&str>, seconds: i64) -> Header {
    Header {
        flags: Flags::SEEN.union(Flags::DRAFT),
        subject: "What the server says".to_owned(),
        draft_id: draft.map(DraftId::new),
        list_id: None,
        category: crate::Category::Primary,
        ..header(remote, &["Drafts"], seconds)
    }
}

fn account_changes(upserts: Vec<Header>, vanished: Vec<&str>) -> ChangeSet {
    ChangeSet { upserts, vanished: vanished.into_iter().map(reference).collect(), ..ChangeSet::new(SyncScope::Account) }
}

fn delete(remotes: &[&str]) -> Call {
    let references = remotes.iter().map(|remote| reference(remote)).collect();
    Call { account: HOME, work: Work::DeleteForever, references, tries: 1 }
}

/// HOME's draft saved at 0 and uploaded as "D1".
fn uploaded(store: &mut MailStore) -> MessageId {
    let id = save(store, "Friday?", 0);
    let save = claim(store, 5);
    saved_as(store, &save, "D1", 6);
    id
}

#[test]
fn a_draft_saved_in_an_account_that_keeps_drafts_on_a_server_is_uploaded_once_the_hold_is_over() {
    let mut store = store();
    let id = save(&mut store, "Friday?", 0);
    assert_eq!(store.upload(id), Some(&Upload::Going { stamp: stamp(0), stage: Stage::first(at(5)) }));
    assert_eq!(store.requests_due(HOME), Some(at(5)));
    assert_eq!(store.claim_saves(HOME, at(4)), [], "a run of saves goes as one");

    let save = claim(&mut store, 5);
    let drafts = mailbox(&store, HOME, "Drafts");
    assert_eq!(save.message, id);
    assert_eq!(save.copy, store.draft(id).unwrap().filed(store.account(HOME).unwrap()));
    assert_eq!(save.copy.to.len(), 1, "addressed to what its fields name so far");
    assert_eq!((save.stamp, save.mailbox.clone(), save.tries), (stamp(0), name("Drafts"), 1));
    assert_eq!(save.flags, store.message(id).unwrap().flags);
    assert_eq!(save.replacing, None, "on no server yet");
    assert!(store.message(id).unwrap().is_filed_in(drafts));
    assert_eq!(store.claim_saves(HOME, at(9)), [], "handed out once");
    assert_eq!(store.requests_due(HOME), None, "its answer is awaited");
}

#[test]
fn a_draft_where_drafts_are_kept_here_alone_is_never_uploaded() {
    let mut store = fixture::demo();
    let draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(PERSONAL).unwrap());
    let id = store.save_draft(draft, None, stamp(0)).unwrap();
    assert_eq!(store.upload(id), None);
    assert_eq!(store.requests_due(PERSONAL), None);
    assert_eq!(store.pending_work(PERSONAL).drafts, 1, "it is here alone");
}

#[test]
fn once_its_server_has_it_the_copy_saved_is_the_drafts_copy_there() {
    let mut store = store();
    let id = uploaded(&mut store);
    let drafts = mailbox(&store, HOME, "Drafts");
    let flags = Flags::SEEN.union(Flags::DRAFT);
    assert_eq!(
        store.server_copy(id),
        Some(&ServerCopy { reference: reference("D1"), mailboxes: vec![drafts], flags, wording: None })
    );
    assert_eq!(store.upload(id), None);
    assert_eq!(store.waiting_since(id), None, "nothing else to ask");
    assert_eq!(store.pending_work(HOME).drafts, 0, "the server has it");

    // Listed by the server, it is the same draft, saying what it says.
    let applied = store.apply_changes(HOME, account_changes(vec![copy_in_drafts("D1", Some("D-1"), 6)], vec![]));
    assert_eq!(applied.unwrap().inserted, [], "nothing new");
    assert_eq!(named(&store, HOME, "D1"), id);
    assert_eq!(store.message(id).unwrap().subject, "Lunch");
    assert_eq!(store.draft(id).map(|draft| draft.text.as_str()), Some("Friday?"));
}

#[test]
fn a_draft_saved_again_keeps_its_copy_until_the_new_save_replaces_it() {
    let mut store = store();
    let id = uploaded(&mut store);
    assert_eq!(save(&mut store, "Friday at noon?", 20), id);
    assert_eq!(store.server_copy(id).map(|copy| &copy.reference), Some(&reference("D1")));
    assert_eq!(store.pending_work(HOME).drafts, 1, "its latest save is here alone");

    let save = claim(&mut store, 25);
    assert_eq!((save.stamp, save.replacing.clone()), (stamp(20), Some(reference("D1"))));
    saved_as(&mut store, &save, "D2", 26);
    assert_eq!(store.server_copy(id).map(|copy| &copy.reference), Some(&reference("D2")));
    assert_eq!(store.message_named(HOME, &reference("D1")), None);
    assert_eq!(store.claim(HOME, at(60)), [], "the server deleted the copy it replaced itself");
}

#[test]
fn a_draft_saved_again_while_its_upload_is_on_its_way_is_uploaded_again_once_answered() {
    let mut store = store();
    let id = save(&mut store, "Friday?", 0);
    let first = claim(&mut store, 5);
    save(&mut store, "Friday at noon?", 7);
    assert_eq!(store.claim_saves(HOME, at(20)), [], "one upload of a draft at a time");

    saved_as(&mut store, &first, "D1", 8);
    assert_eq!(store.upload(id), Some(&Upload::Going { stamp: stamp(7), stage: Stage::first(at(12)) }));
    let second = claim(&mut store, 12);
    assert_eq!(second.copy.text, "Friday at noon?");
    assert_eq!(second.replacing, Some(reference("D1")));
}

#[test]
fn once_the_person_turns_from_ore_a_draft_goes_without_waiting_out_its_hold() {
    let mut store = store();
    save(&mut store, "Friday?", 0);
    assert_eq!(store.unsent_drafts(HOME), 1);
    store.end_hold(at(1));
    let first = claim(&mut store, 1);

    store.answer_save(&first, SaveOutcome::Later, at(2));
    let next_try = store.requests_due(HOME);
    store.end_hold(at(3));
    assert_eq!(store.requests_due(HOME), next_try, "a server out of reach isn't asked any sooner");

    let again = claim(&mut store, 60);
    refused(&mut store, &again, 61);
    assert_eq!(store.unsent_drafts(HOME), 0, "one refused goes nowhere");
}

#[test]
fn an_upload_that_fails_for_a_reason_that_passes_is_made_again_later() {
    let mut store = store();
    let id = save(&mut store, "Friday?", 0);
    let first = claim(&mut store, 5);
    store.answer_save(&first, SaveOutcome::Later, at(6));
    assert_eq!(store.upload(id).and_then(Upload::stage), Some(Stage::Due { at: at(21), tries: 1 }));

    store.hurry(HOME, at(10));
    assert_eq!(claim(&mut store, 10).tries, 2, "past the first, it may have been saved already");
}

/// The server's answer to `save` at `seconds`: it won't keep it, as it is too large.
fn refused(store: &mut MailStore, save: &DraftSave, seconds: i64) {
    store.answer_save(save, SaveOutcome::Refused("Too large.".to_owned()), at(seconds));
}

#[test]
fn an_upload_refused_leaves_the_draft_here_for_the_person_until_it_is_saved_again() {
    let mut store = store();
    let id = save(&mut store, "Friday?", 0);
    let first = claim(&mut store, 5);
    refused(&mut store, &first, 6);
    assert_eq!(store.upload(id), Some(&Upload::Refused { why: "Too large.".to_owned() }));
    store.hurry(HOME, at(7));
    assert_eq!(store.requests_due(HOME), None, "not tried again on its own");
    assert_eq!(store.claim_saves(HOME, at(60)), []);
    let listed: Vec<(MessageId, &str, &str)> = store
        .refused_drafts()
        .iter()
        .map(|refused| (refused.message, refused.draft.text.as_str(), refused.why))
        .collect();
    assert_eq!(listed, [(id, "Friday?", "Too large.")]);
    assert_eq!(store.pending_work(HOME).drafts, 1, "here alone");

    save(&mut store, "Friday at noon?", 30);
    assert_eq!(store.refused_drafts(), []);
    assert_eq!(claim(&mut store, 35).copy.text, "Friday at noon?");
}

#[test]
fn a_draft_saved_again_while_the_upload_refused_was_on_its_way_goes_up_next() {
    let mut store = store();
    let id = save(&mut store, "Friday, with the video", 0);
    let first = claim(&mut store, 5);
    save(&mut store, "Friday, without it", 7);
    refused(&mut store, &first, 8);
    assert_eq!(store.refused_drafts(), [], "the save refused is not the one to keep");
    assert_eq!(store.upload(id), Some(&Upload::Going { stamp: stamp(7), stage: Stage::first(at(12)) }));
    assert_eq!(claim(&mut store, 12).copy.text, "Friday, without it");
}

#[test]
fn a_refused_draft_stays_as_it_is_whatever_its_server_says_of_its_earlier_copy() {
    let mut store = store();
    let id = uploaded(&mut store);
    save(&mut store, "Friday at noon?", 20);
    let second = claim(&mut store, 25);
    refused(&mut store, &second, 26);

    let applied = store.apply_changes(HOME, account_changes(vec![copy_in_drafts("D1", None, 27)], vec![]));
    assert_eq!(applied.unwrap().inserted, []);
    assert_eq!(store.message(id).unwrap().subject, "Lunch", "the draft is the one to keep");

    store.apply_changes(HOME, account_changes(vec![], vec!["D1"])).unwrap();
    assert_eq!(store.draft(id).map(|draft| draft.text.as_str()), Some("Friday at noon?"));
    assert_eq!(store.refused_drafts().len(), 1, "still for the person to open or let go");
}

#[test]
fn refused_drafts_are_listed_newest_first_until_let_go() {
    let mut store = store();
    let older = save(&mut store, "Friday?", 0);
    let mut other = draft(&store, "Saturday?");
    other.id = DraftId::new("D-2");
    let newer = store.save_draft(other, None, stamp(1)).unwrap();
    for save in store.claim_saves(HOME, at(6)) {
        refused(&mut store, &save, 7);
    }
    let listed: Vec<MessageId> = store.refused_drafts().iter().map(|refused| refused.message).collect();
    assert_eq!(listed, [newer, older]);

    store.discard_draft(&DraftId::new("D-2"), None, at(8));
    let listed: Vec<MessageId> = store.refused_drafts().iter().map(|refused| refused.message).collect();
    assert_eq!(listed, [older]);

    // Moved out of Drafts, it is let go too; back in, it waits again.
    let undo = store.apply(&MailIntent::new(Action::Trash, [older]), at(9)).unwrap();
    assert_eq!(store.refused_drafts(), []);
    store.undo(&undo, at(10));
    let listed: Vec<MessageId> = store.refused_drafts().iter().map(|refused| refused.message).collect();
    assert_eq!(listed, [older]);
}

#[test]
fn a_copy_saved_for_a_draft_gone_meanwhile_goes_from_the_server() {
    let mut store = store();
    save(&mut store, "Friday?", 0);
    let save = claim(&mut store, 5);
    store.discard_draft(&DraftId::new("D-1"), None, at(6));
    saved_as(&mut store, &save, "D1", 7);
    assert_eq!(store.claim(HOME, at(7)), [delete(&["D1"])]);
}

#[test]
fn a_draft_that_goes_here_takes_its_upload_and_its_copy_with_it() {
    let mut store = store();
    let id = uploaded(&mut store);
    save(&mut store, "Friday at noon?", 20);
    store.discard_draft(&DraftId::new("D-1"), None, at(21));
    assert_eq!(store.upload(id), None);
    assert_eq!(store.claim_saves(HOME, at(30)), []);
    assert_eq!(store.claim(HOME, at(30)), [delete(&["D1"])]);
}

#[test]
fn a_copy_in_drafts_an_upload_in_doubt_left_there_goes_from_the_server() {
    let mut store = store();
    let id = uploaded(&mut store);
    let changes = account_changes(vec![copy_in_drafts("D0", Some("D-1"), 5)], vec![]);
    assert_eq!(store.apply_changes(HOME, changes).unwrap().inserted, []);
    assert_eq!(store.message_named(HOME, &reference("D0")), None, "no message of its own");
    assert_eq!(named(&store, HOME, "D1"), id);
    assert_eq!(store.claim(HOME, at(10)), [delete(&["D0"])]);
}

#[test]
fn a_copy_of_a_draft_found_by_its_id_is_the_copy_of_a_draft_without_one() {
    let mut store = store();
    let id = save(&mut store, "Friday?", 0);
    let changes = account_changes(vec![copy_in_drafts("D1", Some("D-1"), 1)], vec![]);
    assert_eq!(store.apply_changes(HOME, changes).unwrap().inserted, [], "not new mail");
    assert_eq!(named(&store, HOME, "D1"), id);
    assert_eq!(store.message(id).unwrap().subject, "Lunch", "it says what the draft says");
    assert_eq!(claim(&mut store, 5).replacing, Some(reference("D1")), "the latest save replaces it");
}

#[test]
fn a_draft_moved_to_trash_elsewhere_is_mail_in_trash_and_goes_from_drafts_here() {
    let mut store = store();
    let id = uploaded(&mut store);
    let trashed = Header { mailboxes: vec![name("Trash")], ..copy_in_drafts("T1", Some("D-1"), 30) };
    let applied = store.apply_changes(HOME, account_changes(vec![trashed], vec!["D1"])).unwrap();

    let in_trash = named(&store, HOME, "T1");
    assert_eq!(applied.inserted, [in_trash]);
    assert!(store.message(in_trash).unwrap().is_filed_in(mailbox(&store, HOME, "Trash")));
    assert_eq!(store.message(id), None, "deleted elsewhere, with nothing here its server lacks");
    assert_eq!(store.draft(id), None);
    assert_eq!(store.claim(HOME, at(60)), []);
}

#[test]
fn while_its_upload_waits_a_draft_stays_as_it_is_whatever_its_server_says() {
    let mut store = store();
    let id = uploaded(&mut store);
    save(&mut store, "Friday at noon?", 20);

    // Listed again saying something else, without the draft's id: the draft is the one to keep.
    let applied = store.apply_changes(HOME, account_changes(vec![copy_in_drafts("D1", None, 21)], vec![]));
    assert_eq!(applied.unwrap().inserted, []);
    assert_eq!(named(&store, HOME, "D1"), id);
    assert_eq!(store.message(id).unwrap().subject, "Lunch");

    // Gone from the server, it is uploaded anew.
    store.apply_changes(HOME, account_changes(vec![], vec!["D1"])).unwrap();
    assert_eq!(store.server_copy(id), None);
    assert_eq!(store.draft(id).map(|draft| draft.text.as_str()), Some("Friday at noon?"));
    assert_eq!(claim(&mut store, 25).replacing, None);
}

#[test]
fn once_its_server_has_it_a_draft_written_over_elsewhere_gives_way() {
    let mut store = store();
    let id = uploaded(&mut store);
    let applied = store.apply_changes(HOME, account_changes(vec![copy_in_drafts("D1", None, 30)], vec![]));
    let other = named(&store, HOME, "D1");
    let written_over = Applied { inserted: vec![other], arrived: Vec::new() };
    assert_eq!(applied.unwrap(), written_over, "its body is to come, but it isn't new mail");
    assert_ne!(other, id, "the server's word stands");
    assert_eq!(store.message(other).unwrap().subject, "What the server says");
    assert_eq!(store.draft(other), None, "a draft written elsewhere");
    assert_eq!(store.message(id), None);
}

#[test]
fn a_draft_written_over_elsewhere_in_place_gives_way() {
    let mut store = outlook();
    let id = uploaded(&mut store);
    // In its server's words, as the server has it from Ore's upload.
    let as_uploaded = copy_in_drafts("D1", Some("D-1"), 6);
    let read = |store: &mut MailStore, header: Header| {
        store.apply_changes(HOME, account_changes(vec![header], vec![])).unwrap();
        named(store, HOME, "D1")
    };
    assert_eq!(read(&mut store, as_uploaded.clone()), id);
    let flagged = Header { flags: as_uploaded.flags.union(Flags::FLAGGED), ..as_uploaded.clone() };
    assert_eq!(read(&mut store, flagged), id, "flagged elsewhere, it says what it said");

    let mut store = MailStore::restore(saved(&store.take_changes())).unwrap();
    let written_over = Header { preview: "Saturday instead?".to_owned(), ..as_uploaded };
    let other = read(&mut store, written_over.clone());
    assert_ne!(other, id, "Outlook changes a draft in place, under its name");
    assert_eq!(store.message(other).unwrap().preview, "Saturday instead?");
    assert_eq!((store.draft(other), store.message(id)), (None, None), "a draft written elsewhere now");
    assert_eq!(read(&mut store, written_over), other, "listed again, it is the same message");
    assert_eq!(store.claim(HOME, at(60)), [], "nothing goes from the server");
}

#[test]
fn a_draft_sent_elsewhere_in_place_is_the_message_sent() {
    let mut store = outlook();
    let id = uploaded(&mut store);
    let sent = Header {
        flags: Flags::SEEN,
        message_id: Some("sent@example.com".to_owned()),
        // Its server files what it sends there.
        mailboxes: vec![name("Projects")],
        ..copy_in_drafts("D1", Some("D-1"), 30)
    };
    store.apply_changes(HOME, account_changes(vec![sent.clone()], vec![])).unwrap();
    let message = named(&store, HOME, "D1");
    assert_eq!(store.message(message).unwrap().subject, "What the server says");
    assert_eq!((store.draft(message), store.message(id)), (None, None), "no draft is left to send again");

    // Saved here since, that save is a draft still, and never takes the sent message's place.
    let mut store = outlook();
    let id = uploaded(&mut store);
    save(&mut store, "Friday at noon?", 20);
    store.apply_changes(HOME, account_changes(vec![sent], vec![])).unwrap();
    assert_ne!(named(&store, HOME, "D1"), id);
    assert_eq!(store.draft(id).map(|draft| draft.text.as_str()), Some("Friday at noon?"));
    assert_eq!(claim(&mut store, 25).replacing, None, "the message sent stays on the server");
}

#[test]
fn a_flag_changed_while_a_draft_waits_to_be_uploaded_goes_with_it() {
    let mut store = store();
    let id = save(&mut store, "Friday?", 0);
    store.apply(&MailIntent::new(Action::Flag(true), [id]), at(1)).unwrap();
    assert_eq!(store.claim(HOME, at(30)), [], "no copy to change");
    let save = claim(&mut store, 30);
    assert!(save.flags.contains(Flags::FLAGGED));
    saved_as(&mut store, &save, "D1", 31);
    assert_eq!(store.waiting_since(id), None);
    assert_eq!(store.claim(HOME, at(60)), []);
}

#[test]
fn a_flag_changed_while_an_upload_is_on_its_way_is_asked_of_its_copy_after_it() {
    let mut store = store();
    let id = save(&mut store, "Friday?", 0);
    let save = claim(&mut store, 5);
    store.apply(&MailIntent::new(Action::Flag(true), [id]), at(6)).unwrap();
    saved_as(&mut store, &save, "D1", 7);
    assert_eq!(store.waiting_since(id), Some(at(7)));

    let calls = store.claim(HOME, at(12));
    let change = Change { set: Flags::FLAGGED, clear: Flags::empty(), refile: None };
    assert_eq!(
        calls,
        [Call { account: HOME, work: Work::Change(change), references: vec![reference("D1")], tries: 1 }]
    );
}

#[test]
fn a_draft_moved_to_another_account_goes_from_the_first_ones_server() {
    let mut store = store();
    let elsewhere = AccountId(9);
    let account = Account::new(elsewhere, Provider::Imap(crate::fixture::servers()), "me@elsewhere.example", "Me");
    let drafts = Mailbox::new(MailboxId(900), elsewhere, MailboxRole::Drafts, "Drafts");
    let inbox = Mailbox::new(MailboxId(901), elsewhere, MailboxRole::Inbox, "Inbox");
    store.add_account(account, vec![inbox, drafts]).unwrap();
    let id = uploaded(&mut store);

    let mut moved = store.draft(id).unwrap().clone();
    moved.send_from(store.account(elsewhere).unwrap(), "me@elsewhere.example");
    assert_eq!(store.save_draft(moved, None, stamp(20)), Ok(id));
    assert_eq!(store.server_copy(id), None);
    assert_eq!(store.upload(id), None, "kept here alone, as that account keeps its drafts");
    assert_eq!(store.claim(HOME, at(20)), [delete(&["D1"])]);
}

#[test]
fn a_draft_moved_while_its_upload_is_on_its_way_takes_only_its_new_servers_answer() {
    let mut store = listed();
    let elsewhere = AccountId(9);
    let account = Account::new(elsewhere, Provider::Imap(fixture::servers()), "me@elsewhere.example", "Me");
    store.add_account(account, Vec::new()).unwrap();
    store.replace_mailboxes(elsewhere, crate::store::sync::tests::home_listing()).unwrap();
    let id = save(&mut store, "Friday?", 0);
    let first = claim(&mut store, 5);

    let mut moved = store.draft(id).unwrap().clone();
    moved.send_from(store.account(elsewhere).unwrap(), "me@elsewhere.example");
    store.save_draft(moved, None, stamp(6)).unwrap();
    let second = store.claim_saves(elsewhere, at(11)).remove(0);
    assert_eq!((first.message, first.tries), (second.message, second.tries), "told apart by their accounts alone");

    saved_as(&mut store, &first, "D1", 12);
    assert_eq!(store.server_copy(id), None, "the first server's name for it is no copy of the second's");
    assert_eq!(store.claim(HOME, at(12)), [delete(&["D1"])]);
    saved_as(&mut store, &second, "E1", 13);
    assert_eq!(store.server_copy(id).map(|copy| copy.reference.clone()), Some(reference("E1")));
    assert!(MailStore::restore(saved(&store.take_changes())).is_ok());
}

#[test]
fn a_copy_an_upload_in_doubt_left_of_a_draft_gone_since_never_comes_back_as_a_draft() {
    let drafts = || SyncScope::Mailbox(name("Drafts"));
    let mut store = store();
    save(&mut store, "Friday?", 0);
    let unanswered = claim(&mut store, 5);
    store.discard_draft(&DraftId::new("D-1"), None, at(6));
    store.answer_save(&unanswered, SaveOutcome::Later, at(7));

    store.apply_changes(HOME, upserts(drafts(), vec![copy_in_drafts("D1", Some("D-1"), 5)])).unwrap();
    assert_eq!(store.message_named(HOME, &reference("D1")), None, "sent or thrown away, it isn't there to send");
    assert_eq!(store.claim(HOME, at(8)), [delete(&["D1"])]);

    // Taken back from the outbox, it is a draft again, and that copy is another's no more.
    let id = save(&mut store, "Friday?", 20);
    store.apply_changes(HOME, upserts(drafts(), vec![copy_in_drafts("D2", Some("D-1"), 21)])).unwrap();
    assert_eq!(named(&store, HOME, "D2"), id);
}

#[test]
fn names_gone_stale_leave_a_draft_written_here_to_find_its_copy_again() {
    let mut store = store();
    let id = uploaded(&mut store);
    let drafts = SyncScope::Mailbox(name("Drafts"));
    let reset = ChangeSet { reset: true, ..upserts(drafts, vec![copy_in_drafts("N1", Some("D-1"), 40)]) };
    store.apply_changes(HOME, reset).unwrap();
    assert_eq!(named(&store, HOME, "N1"), id);
    assert_eq!(store.draft(id).map(|draft| draft.text.as_str()), Some("Friday?"));
    assert_eq!(store.claim(HOME, at(60)), [], "nothing to delete: that is its copy");
}

#[test]
fn where_an_upload_stood_is_kept_and_a_try_on_its_way_is_made_again() {
    let mut store = listed();
    let id = save(&mut store, "Friday?", 0);
    claim(&mut store, 5);
    let mut saved = saved(&store.take_changes());
    let restored = MailStore::restore(saved.clone()).unwrap();
    let stage = Stage::Due { at: at(5), tries: 1 };
    assert_eq!(restored.upload(id), Some(&Upload::Going { stamp: stamp(0), stage }), "in doubt, made again at once");

    saved.uploads.push((MessageId(4040), Upload::Going { stamp: stamp(0), stage }));
    assert!(MailStore::restore(saved).is_err(), "an upload of no draft written here");
}

#[test]
fn a_draft_refused_is_still_refused_once_ore_opens_again() {
    let mut store = listed();
    let id = save(&mut store, "Friday?", 0);
    let first = claim(&mut store, 5);
    refused(&mut store, &first, 6);
    let restored = MailStore::restore(saved(&store.take_changes())).unwrap();
    assert_eq!(restored.upload(id), Some(&Upload::Refused { why: "Too large.".to_owned() }));
    assert_eq!(restored.requests_due(HOME), None);
}

#[test]
fn a_draft_deleted_for_good_never_comes_back_from_an_upload_in_doubt() {
    let mut store = store();
    let id = save(&mut store, "Friday?", 0);
    let unanswered = claim(&mut store, 5);
    store.answer_save(&unanswered, SaveOutcome::Later, at(6));
    for action in [Action::Trash, Action::DeleteForever] {
        store.apply(&MailIntent { action, messages: vec![id] }, at(7)).unwrap();
    }

    let drafts = SyncScope::Mailbox(name("Drafts"));
    store.apply_changes(HOME, upserts(drafts, vec![copy_in_drafts("D1", Some("D-1"), 5)])).unwrap();
    assert_eq!(store.message_named(HOME, &reference("D1")), None);
    assert_eq!(store.claim(HOME, at(8)), [delete(&["D1"])]);
}
