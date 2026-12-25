use crate::fixture::{self, PERSONAL};
use crate::store::sync::tests::{
    HOME, WORK, at, header, home_listing, listed, mailbox, name, named, reference, store, upserts, work_listing,
};
use crate::store::tests::{delete_forever, open_from, saved};
use crate::{
    Account, AccountId, Action, Applied, Call, Change, ChangeSet, Directory, Draft, DraftId, DraftSave, DraftVersion,
    Flags, Header, Hold, MailIntent, MailStore, Mailbox, MailboxId, MailboxRole, MessageId, Outcome, Prefill, Provider,
    Refile, RemoteMailbox, SaveOutcome, SavedCopy, ServerCopy, Stage, Stamp, SyncScope, Upload, Wording, Work,
};

pub(super) fn draft(store: &MailStore, text: &str) -> Draft {
    let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(HOME).unwrap());
    draft.to = "Ploy <ploy@example.com>, bob".to_owned();
    draft.subject = "Lunch".to_owned();
    draft.text = text.to_owned();
    draft
}

pub(super) fn stamp(seconds: i64) -> Stamp {
    fixture::stamp(at(seconds))
}

/// The upload of what was saved at `saved`, due at `due`, of a draft being written since `since`.
fn going(saved: i64, since: i64, due: i64) -> Upload {
    Upload::Going { stamp: stamp(saved), hold: Hold::Writing { since: at(since) }, stage: Stage::first(at(due)) }
}

/// HOME's draft saved at `seconds`, saying `text`.
pub(super) fn save(store: &mut MailStore, text: &str, seconds: i64) -> MessageId {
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
pub(super) fn claim(store: &mut MailStore, seconds: i64) -> DraftSave {
    let mut saves = store.claim_saves(HOME, at(seconds));
    assert_eq!(saves.len(), 1, "one upload due: {saves:?}");
    saves.remove(0)
}

/// `save` answered at `seconds` with its copy saved as `remote`.
pub(super) fn saved_as(store: &mut MailStore, save: &DraftSave, remote: &str, seconds: i64) {
    store.answer_save(save, SaveOutcome::Saved(reference(remote).into()), at(seconds));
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

fn let_go(remotes: &[&str]) -> Call {
    let references = remotes.iter().map(|remote| reference(remote)).collect();
    Call { account: HOME, work: Work::LetGo(None), references, from: None, tries: 1 }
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
    assert_eq!(store.upload(id), Some(&going(0, 0, 5)));
    assert_eq!(store.requests_due(HOME), Some(at(5)));
    assert_eq!(store.claim_saves(HOME, at(4)), [], "a run of saves goes as one");

    let save = claim(&mut store, 5);
    let drafts = mailbox(&store, HOME, "Drafts");
    assert_eq!(save.message, id);
    assert_eq!(save.copy, store.draft(id).unwrap().filed(store.account(HOME).unwrap()));
    assert_eq!(save.copy.to.len(), 1, "addressed to what its fields name so far");
    assert_eq!((save.stamp, save.mailbox.clone(), save.tries), (stamp(0), name("Drafts"), 1));
    assert_eq!(save.flags, store.message(id).unwrap().flags);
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
        Some(&ServerCopy {
            reference: Some(reference("D1")),
            mailboxes: [drafts].into(),
            flags,
            wording: None,
            version: None
        })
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
fn a_draft_saved_again_keeps_its_copy_until_the_new_one_is_kept_then_that_goes() {
    let mut store = store();
    let id = uploaded(&mut store);
    assert_eq!(save(&mut store, "Friday at noon?", 20), id);
    assert_eq!(store.server_copy(id).and_then(|copy| copy.reference.as_ref()), Some(&reference("D1")));
    assert_eq!(store.pending_work(HOME).drafts, 1, "its latest save is here alone");

    let save = claim(&mut store, 25);
    assert_eq!(save.stamp, stamp(20));
    assert_eq!(store.claim(HOME, at(25)), [], "the only copy the server has is left to it");
    saved_as(&mut store, &save, "D2", 26);
    assert_eq!(store.server_copy(id).and_then(|copy| copy.reference.as_ref()), Some(&reference("D2")));
    assert_eq!(store.message_named(HOME, &reference("D1")), None);

    // The server fails to delete it: the draft is saved all the same, and it is asked again.
    let first = store.claim(HOME, at(26));
    assert_eq!(first, [let_go(&["D1"])]);
    store.answer(&first[0], Outcome::Later, at(27));
    assert_eq!(store.upload(id), None);
    store.apply_changes(HOME, account_changes(vec![copy_in_drafts("D1", Some("D-1"), 6)], vec![])).unwrap();
    assert_eq!(store.message_named(HOME, &reference("D1")), None, "nor is it a draft of its own meanwhile");
    assert_eq!(store.claim(HOME, at(60)), [Call { tries: 2, ..let_go(&["D1"]) }]);
}

#[test]
fn a_draft_saved_again_while_its_upload_is_on_its_way_is_uploaded_again_once_answered() {
    let mut store = store();
    let id = save(&mut store, "Friday?", 0);
    let first = claim(&mut store, 5);
    save(&mut store, "Friday at noon?", 7);
    assert_eq!(store.claim_saves(HOME, at(20)), [], "one upload of a draft at a time");

    saved_as(&mut store, &first, "D1", 8);
    assert_eq!(store.upload(id), Some(&going(7, 5, 12)));
    let second = claim(&mut store, 12);
    assert_eq!(second.copy.text, "Friday at noon?");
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
pub(super) fn refused(store: &mut MailStore, save: &DraftSave, seconds: i64) {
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
    assert_eq!(store.upload(id), Some(&going(7, 5, 12)));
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
fn what_is_done_with_a_refused_draft_is_done_with_its_earlier_copy() {
    let mut store = store();
    let id = uploaded(&mut store);
    save(&mut store, "Friday, with the video", 20);
    let second = claim(&mut store, 25);
    store.apply(&MailIntent::one(Action::Trash, id), at(26)).unwrap();
    assert_eq!(store.claim(HOME, at(40)), [], "it waits for the copy the upload is to make");
    refused(&mut store, &second, 41);

    let thrown_away = store.claim(HOME, at(41));
    let trash = Change { set: Flags::empty(), clear: Flags::empty(), refile: Some(Refile::To(vec![name("Trash")])) };
    assert_eq!(thrown_away.iter().map(|call| &call.work).collect::<Vec<_>>(), [&Work::Change(trash)]);
    assert_eq!(thrown_away[0].references, [reference("D1")]);
    store.answer(&thrown_away[0], Outcome::Done { renamed: Vec::new() }, at(42));
    assert!(!store.has_unsent(HOME), "or it would count as unsent for good");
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
    assert_eq!(store.claim(HOME, at(7)), [let_go(&["D1"])]);
}

#[test]
fn a_draft_that_goes_here_takes_its_upload_and_its_copy_with_it() {
    let mut store = store();
    let id = uploaded(&mut store);
    save(&mut store, "Friday at noon?", 20);
    store.discard_draft(&DraftId::new("D-1"), None, at(21));
    assert_eq!(store.upload(id), None);
    assert_eq!(store.claim_saves(HOME, at(30)), []);
    assert_eq!(store.claim(HOME, at(30)), [let_go(&["D1"])]);
}

#[test]
fn a_copy_in_drafts_an_upload_in_doubt_left_there_goes_from_the_server() {
    let mut store = store();
    let id = save(&mut store, "Friday?", 0);
    let unanswered = claim(&mut store, 5);
    store.answer_save(&unanswered, SaveOutcome::Later, at(6));
    let again = claim(&mut store, 4_000);
    saved_as(&mut store, &again, "D1", 4_001);
    let changes = account_changes(vec![copy_in_drafts("D0", Some("D-1"), 5)], vec![]);
    assert_eq!(store.apply_changes(HOME, changes).unwrap().inserted, []);
    assert_eq!(store.message_named(HOME, &reference("D0")), None, "no message of its own");
    assert_eq!(named(&store, HOME, "D1"), id);
    assert_eq!(store.claim(HOME, at(4_002)), [let_go(&["D0"])]);
}

/// Found by a search while its upload was out, a copy reads as one an earlier upload left there: its
/// server saying it is the draft's, it is, and isn't deleted.
#[test]
fn a_copy_taken_for_one_to_delete_before_its_upload_is_answered_is_the_drafts_and_stays() {
    let mut store = store();
    let id = uploaded(&mut store);
    save(&mut store, "Saturday?", 10);
    let unanswered = claim(&mut store, 15);
    store.answer_save(&unanswered, SaveOutcome::Later, at(16));
    let again = claim(&mut store, 4_000);
    store.apply_changes(HOME, account_changes(vec![copy_in_drafts("D2", Some("D-1"), 5)], vec![])).unwrap();
    assert_eq!(store.message_named(HOME, &reference("D2")), None, "D1 is the draft's copy yet");
    saved_as(&mut store, &again, "D2", 4_001);
    assert_eq!(named(&store, HOME, "D2"), id);
    assert_eq!(store.claim(HOME, at(4_002)), [let_go(&["D1"])], "the one it takes the place of alone");
}

#[test]
fn a_draft_written_elsewhere_beside_the_copy_of_one_here_is_a_draft_of_its_own() {
    let mut store = store();
    let id = uploaded(&mut store);
    // Every upload was answered: only Ore on another computer, or the server's page, wrote it.
    store.apply_changes(HOME, account_changes(vec![copy_in_drafts("E1", Some("D-1"), 30)], vec![])).unwrap();
    let elsewhere = named(&store, HOME, "E1");
    assert_eq!((store.draft(elsewhere), store.message(id).is_some()), (None, true), "both are here");
    assert_eq!(store.claim(HOME, at(60)), [], "and neither goes from the server");

    // The copy it was written over goes in a change set after it.
    store.apply_changes(HOME, account_changes(vec![], vec!["D1"])).unwrap();
    assert_eq!((store.message(id), store.message(elsewhere).is_some()), (None, true), "the latest word stands");
}

#[test]
fn a_draft_written_over_elsewhere_under_a_new_name_gives_way_to_what_it_says_there() {
    let mut store = store();
    let id = uploaded(&mut store);
    let changes = account_changes(vec![copy_in_drafts("E1", Some("D-1"), 30)], vec!["D1"]);
    store.apply_changes(HOME, changes).unwrap();
    let elsewhere = named(&store, HOME, "E1");
    assert_eq!(store.message(elsewhere).unwrap().subject, "What the server says");
    assert_eq!(store.message(id), None);
    assert_eq!(store.claim(HOME, at(60)), [], "nothing goes from the server");
}

#[test]
fn a_draft_saved_here_and_written_over_elsewhere_is_kept_as_both() {
    let mut store = store();
    let id = uploaded(&mut store);
    save(&mut store, "Friday at noon?", 20);
    let changes = account_changes(vec![copy_in_drafts("E1", Some("D-1"), 21)], vec!["D1"]);
    store.apply_changes(HOME, changes).unwrap();
    assert!(store.message_named(HOME, &reference("E1")).is_some_and(|elsewhere| elsewhere != id));
    assert_eq!(store.draft(id).map(|draft| draft.text.as_str()), Some("Friday at noon?"));
    let beside = claim(&mut store, 25);
    saved_as(&mut store, &beside, "D2", 26);
    assert_eq!(store.claim(HOME, at(60)), [], "uploaded beside the other");
}

#[test]
fn a_draft_whose_unanswered_save_took_the_copys_place_is_kept_once() {
    let mut store = store();
    let id = uploaded(&mut store);
    save(&mut store, "Friday at noon?", 20);
    let unanswered = claim(&mut store, 25);
    store.answer_save(&unanswered, SaveOutcome::Later, at(26));
    let changes = account_changes(vec![copy_in_drafts("D2", Some("D-1"), 25)], vec!["D1"]);
    assert_eq!(store.apply_changes(HOME, changes).unwrap().inserted, []);
    assert_eq!(named(&store, HOME, "D2"), id, "it got there");
    let again = claim(&mut store, 4_000);
    saved_as(&mut store, &again, "D3", 4_001);
    assert_eq!(store.claim(HOME, at(4_001)), [let_go(&["D2"])]);
}

#[test]
fn a_draft_sent_on_the_servers_own_page_is_mail_sent_and_no_draft_here() {
    let sent = || Header { flags: Flags::SEEN, ..header("D1", &["Sent"], 30) };
    let mut store = store();
    let mut listing = crate::store::sync::tests::home_listing();
    listing.push(RemoteMailbox::new(name("Sent"), MailboxRole::Sent, "Sent"));
    store.replace_mailboxes(HOME, listing).unwrap();
    let id = uploaded(&mut store);
    let mut saved_since = store.clone();

    store.apply_changes(HOME, account_changes(vec![sent()], vec![])).unwrap();
    let went = named(&store, HOME, "D1");
    assert_eq!((store.message(id), store.draft(went)), (None, None), "there is nothing left to send");

    // Saved here since, what was written isn't lost with it.
    save(&mut saved_since, "Friday at noon?", 20);
    saved_since.apply_changes(HOME, account_changes(vec![sent()], vec![])).unwrap();
    assert_ne!(named(&saved_since, HOME, "D1"), id);
    assert_eq!(saved_since.draft(id).map(|draft| draft.text.as_str()), Some("Friday at noon?"));
    let save = claim(&mut saved_since, 25);
    saved_as(&mut saved_since, &save, "D2", 26);
    assert_eq!(saved_since.claim(HOME, at(60)), [], "the message sent stays on the server");
}

#[test]
fn a_copy_listed_before_its_upload_is_answered_is_the_drafts_once_it_is() {
    let mut store = store();
    let id = uploaded(&mut store);
    save(&mut store, "Friday at noon?", 20);
    let going = claim(&mut store, 25);
    store.apply_changes(HOME, account_changes(vec![copy_in_drafts("D2", Some("D-1"), 25)], vec![])).unwrap();
    saved_as(&mut store, &going, "D2", 26);
    assert_eq!(named(&store, HOME, "D2"), id);
    assert_eq!(store.messages_in(crate::Scope::Mailbox(mailbox(&store, HOME, "Drafts"))), [id]);

    // Thrown away before the answer, it goes from here and from the server.
    save(&mut store, "Saturday?", 40);
    let going = claim(&mut store, 45);
    store.apply_changes(HOME, account_changes(vec![copy_in_drafts("D3", Some("D-1"), 45)], vec!["D2"])).unwrap();
    store.discard_draft(&DraftId::new("D-1"), None, at(46));
    saved_as(&mut store, &going, "D3", 47);
    assert_eq!(store.message_named(HOME, &reference("D3")), None);
    assert_eq!(store.claim(HOME, at(48)), [let_go(&["D3", "D1"])]);
}

#[test]
fn a_copy_of_a_draft_found_by_its_id_is_the_copy_of_a_draft_whose_upload_was_never_answered() {
    let mut store = store();
    let id = save(&mut store, "Friday?", 0);
    let unanswered = claim(&mut store, 5);
    store.answer_save(&unanswered, SaveOutcome::Later, at(6));
    let changes = account_changes(vec![copy_in_drafts("D1", Some("D-1"), 1)], vec![]);
    assert_eq!(store.apply_changes(HOME, changes).unwrap().inserted, [], "not new mail");
    assert_eq!(named(&store, HOME, "D1"), id);
    assert_eq!(store.message(id).unwrap().subject, "Lunch", "it says what the draft says");
    let again = claim(&mut store, 4_000);
    saved_as(&mut store, &again, "D2", 4_001);
    assert_eq!(store.claim(HOME, at(4_001)), [let_go(&["D1"])], "the latest save takes its place");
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
    claim(&mut store, 25);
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

    let mut store = open_from(saved(&store.take_changes())).unwrap();
    let written_over = Header { preview: "Saturday instead?".to_owned(), ..as_uploaded };
    let other = read(&mut store, written_over.clone());
    assert_ne!(other, id, "Outlook changes a draft in place, under its name");
    assert_eq!(store.message(other).unwrap().preview, "Saturday instead?");
    assert_eq!((store.draft(other), store.message(id)), (None, None), "a draft written elsewhere now");
    assert_eq!(read(&mut store, written_over), other, "listed again, it is the same message");
    assert_eq!(store.claim(HOME, at(60)), [], "nothing goes from the server");
}

/// A flag alone moves its version there, and so does what Ore uploads.
#[test]
fn a_draft_written_here_keeps_what_it_says_in_whatever_version_its_server_has_it() {
    let mut store = outlook();
    let id = uploaded(&mut store);
    store.take_changes();
    for version in ["1", "2"] {
        let listed = Header { version: Some(DraftVersion::new(version)), ..copy_in_drafts("D1", Some("D-1"), 6) };
        store.apply_changes(HOME, account_changes(vec![listed], vec![])).unwrap();
        assert_eq!(named(&store, HOME, "D1"), id);
        assert_eq!(store.draft(id).map(|draft| draft.text.as_str()), Some("Friday?"));
        assert_eq!(store.take_changes().forgotten_bodies().count(), 0, "it says what was written here");
    }
}

#[test]
fn a_draft_written_over_elsewhere_in_its_text_alone_gives_way_too() {
    let mut store = outlook();
    let id = uploaded(&mut store);
    let filed = store.message(id).unwrap().clone();
    // Its server says all else of it as it is here.
    let as_uploaded = Header {
        from: crate::Address::clone(&filed.from),
        to: filed.to.to_vec(),
        subject: filed.subject,
        received: filed.received,
        message_id: filed.message_id.map(|id| id.to_string()),
        ..copy_in_drafts("D1", Some("D-1"), 6)
    };
    let written_over = Header { preview: "Saturday instead?".to_owned(), ..as_uploaded.clone() };
    store.apply_changes(HOME, account_changes(vec![as_uploaded], vec![])).unwrap();
    assert_eq!(named(&store, HOME, "D1"), id);
    store.apply_changes(HOME, account_changes(vec![written_over], vec![])).unwrap();
    let other = named(&store, HOME, "D1");
    assert_eq!((store.draft(other), store.message(id)), (None, None), "what it said here is no more");
}

/// The draft in HOME's Drafts, Outlook's "D1", marked `mark` and read whole to say `says`.
fn read_whole(mark: &str, says: &str) -> Header {
    Header { version: Some(DraftVersion::new(mark).saying(says)), ..copy_in_drafts("D1", Some("D-1"), 6) }
}

/// [`uploaded`], its server telling the version it made, "1" saying "friday".
fn uploaded_in_a_version(store: &mut MailStore) -> MessageId {
    let id = save(store, "Friday?", 0);
    let save = claim(store, 5);
    let made = read_whole("1", "friday");
    let copy = SavedCopy { reference: reference("D1"), wording: Some(Wording::of(&made)), version: made.version };
    store.answer_save(&save, SaveOutcome::Saved(copy), at(6));
    id
}

#[test]
fn a_draft_saved_here_and_written_over_elsewhere_in_place_is_kept_as_both() {
    // Its listing says otherwise, or all that does is what it says read whole.
    let written_over = [
        Header { preview: "Saturday?".to_owned(), ..read_whole("2", "saturday") },
        Header { version: Some(DraftVersion::new("2")), preview: "Saturday?".to_owned(), ..read_whole("2", "") },
        read_whole("2", "friday, and the menu"),
    ];
    for written_over in written_over {
        let mut store = outlook();
        let id = uploaded_in_a_version(&mut store);
        save(&mut store, "Friday at noon?", 20);
        store.apply_changes(HOME, account_changes(vec![written_over.clone()], vec![])).unwrap();
        let theirs = named(&store, HOME, "D1");
        assert_ne!(theirs, id, "{written_over:?}");
        assert_eq!(store.draft(id).map(|draft| draft.text.as_str()), Some("Friday at noon?"));

        let save = claim(&mut store, 25);
        saved_as(&mut store, &save, "D2", 26);
        assert_eq!((named(&store, HOME, "D1"), named(&store, HOME, "D2")), (theirs, id));
        assert_eq!(store.claim(HOME, at(60)), [], "neither goes from the server");
    }
}

#[test]
fn a_draft_is_let_go_of_as_the_last_version_known_to_say_what_was_written_here() {
    let as_uploaded = DraftVersion::new("1").saying("friday");
    let marked = Header { version: Some(DraftVersion::new("2")), ..read_whole("2", "") };
    // What a list alone tells of another version says less than what it was uploaded as.
    for (listed, let_go) in
        [(marked, as_uploaded), (read_whole("2", "friday"), DraftVersion::new("2").saying("friday"))]
    {
        let mut store = outlook();
        let id = uploaded_in_a_version(&mut store);
        store.apply_changes(HOME, account_changes(vec![listed], vec![])).unwrap();
        assert_eq!(named(&store, HOME, "D1"), id);
        store.discard_draft(&DraftId::new("D-1"), None, at(20));
        let calls = store.claim(HOME, at(20));
        assert_eq!(calls.iter().map(|call| &call.work).collect::<Vec<_>>(), [&Work::LetGo(Some(let_go))]);
    }
}

#[test]
fn a_copy_let_go_of_and_sent_or_written_on_elsewhere_is_there_again() {
    let sent = Header { flags: Flags::SEEN, mailboxes: vec![name("Projects")], version: None, ..read_whole("2", "") };
    let written_on = read_whole("2", "saturday");
    for theirs in [sent, written_on] {
        let mut store = outlook();
        uploaded_in_a_version(&mut store);
        store.discard_draft(&DraftId::new("D-1"), None, at(20));
        // As it was, or in a version that may say the same, it is on its way out.
        let unsaid = Header { version: Some(DraftVersion::new("2")), ..read_whole("2", "") };
        store.apply_changes(HOME, account_changes(vec![read_whole("1", "friday")], vec![])).unwrap();
        store.apply_changes(HOME, account_changes(vec![unsaid], vec![])).unwrap();
        assert_eq!(store.message_named(HOME, &reference("D1")), None);

        store.apply_changes(HOME, account_changes(vec![theirs.clone()], vec![])).unwrap();
        named(&store, HOME, "D1");
        assert_eq!(store.claim(HOME, at(60)), [], "{theirs:?} stays on the server");
    }
}

#[test]
fn a_copy_its_server_finds_changed_elsewhere_as_it_is_let_go_of_is_let_be() {
    let mut store = outlook();
    uploaded_in_a_version(&mut store);
    store.discard_draft(&DraftId::new("D-1"), None, at(20));
    let call = store.claim(HOME, at(20)).remove(0);
    store.answer(&call, Outcome::Elsewhere, at(21));
    assert_eq!((store.claim(HOME, at(4_000)), store.has_unsent(HOME)), (Vec::new(), false));
    store.apply_changes(HOME, account_changes(vec![read_whole("1", "friday")], vec![])).unwrap();
    named(&store, HOME, "D1");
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
    let save = claim(&mut store, 25);
    saved_as(&mut store, &save, "D2", 26);
    assert_eq!(store.claim(HOME, at(60)), [], "the message sent stays on the server");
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
        [Call { account: HOME, work: Work::Change(change), references: vec![reference("D1")], from: None, tries: 1 }]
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
    assert_eq!(store.claim(HOME, at(20)), [let_go(&["D1"])]);
}

#[test]
fn a_star_on_a_draft_gmail_was_given_is_asked_of_its_copy_after_it() {
    let mut store = store();
    let mut listing = work_listing();
    listing.push(RemoteMailbox::new(name("DRAFT"), MailboxRole::Drafts, "DRAFT"));
    store.replace_mailboxes(WORK, listing).unwrap();
    let draft = Draft::start(DraftId::new("D-2"), &Prefill::default(), store.account(WORK).unwrap());
    let id = store.save_draft(draft, None, stamp(0)).unwrap();
    store.apply(&MailIntent::new(Action::Flag(true), [id]), at(1)).unwrap();
    let saves = store.claim_saves(WORK, at(5));
    store.answer_save(&saves[0], SaveOutcome::Saved(reference("m1").into()), at(6));

    assert!(store.message(id).unwrap().is_flagged(), "starred here all along");
    let star = Change { set: Flags::FLAGGED, clear: Flags::empty(), refile: None };
    let asked =
        Call { account: WORK, work: Work::Change(star), references: vec![reference("m1")], from: None, tries: 1 };
    assert_eq!(store.claim(WORK, at(11)), [asked], "Gmail keeps no star given with a draft");
}

#[test]
fn the_labels_a_draft_wears_stay_on_it_and_are_put_on_its_new_copy() {
    let mut store = store();
    let mut listing = work_listing();
    listing.push(RemoteMailbox::new(name("DRAFT"), MailboxRole::Drafts, "DRAFT"));
    store.replace_mailboxes(WORK, listing).unwrap();
    let mut draft = Draft::start(DraftId::new("D-2"), &Prefill::default(), store.account(WORK).unwrap());
    let id = store.save_draft(draft.clone(), None, stamp(0)).unwrap();
    let first = store.claim_saves(WORK, at(5)).remove(0);
    store.answer_save(&first, SaveOutcome::Saved(reference("m1").into()), at(6));
    let design = mailbox(&store, WORK, "Label_1");
    store.apply(&MailIntent::new(Action::Labels { add: vec![design], remove: Vec::new() }, [id]), at(7)).unwrap();
    for call in store.claim(WORK, at(12)) {
        store.answer(&call, Outcome::Done { renamed: Vec::new() }, at(13));
    }

    draft.text = "Friday at noon?".to_owned();
    store.save_draft(draft, None, stamp(20)).unwrap();
    assert!(store.message(id).unwrap().is_filed_in(design), "as it was");
    let again = store.claim_saves(WORK, at(25)).remove(0);
    store.answer_save(&again, SaveOutcome::Saved(reference("m2").into()), at(26));
    assert!(store.message(id).unwrap().is_filed_in(design));
    let on = Refile::Labels { add: vec![name("Label_1")], remove: Vec::new() };
    let labels = Change { set: Flags::empty(), clear: Flags::empty(), refile: Some(on) };
    let asked =
        Call { account: WORK, work: Work::Change(labels), references: vec![reference("m2")], from: None, tries: 1 };
    assert!(store.claim(WORK, at(31)).contains(&asked), "its server files a new copy in Drafts alone");
}

/// Whether its server had heard it was thrown away or not, the save that takes it out of Trash
/// puts it in Drafts there, and nothing more is asked of it.
#[test]
fn a_draft_thrown_away_and_gone_on_with_is_a_draft_on_its_server_again() {
    for heard in [false, true] {
        let mut store = store();
        let mut listing = work_listing();
        listing.push(RemoteMailbox::new(name("DRAFT"), MailboxRole::Drafts, "DRAFT"));
        store.replace_mailboxes(WORK, listing).unwrap();
        let draft = Draft::start(DraftId::new("D-2"), &Prefill::default(), store.account(WORK).unwrap());
        let id = store.save_draft(draft.clone(), None, stamp(0)).unwrap();
        let first = store.claim_saves(WORK, at(5)).remove(0);
        store.answer_save(&first, SaveOutcome::Saved(reference("m1").into()), at(6));
        store.apply(&MailIntent::new(Action::Trash, [id]), at(10)).unwrap();
        if heard {
            for call in store.claim(WORK, at(20)) {
                store.answer(&call, Outcome::Done { renamed: Vec::new() }, at(21));
            }
        }
        assert!(!store.is_draft(id));

        assert_eq!(store.save_draft(draft, Some(id), stamp(30)), Ok(id));
        assert!(store.is_draft(id), "out of Trash");
        assert_eq!(store.claim(WORK, at(35)), [], "its upload says it all");
        let again = store.claim_saves(WORK, at(35)).remove(0);
        store.answer_save(&again, SaveOutcome::Saved(reference("m2").into()), at(36));
        let thrown_away = Call { account: WORK, ..let_go(&["m1"]) };
        assert_eq!(store.claim(WORK, at(60)), [thrown_away], "heard: {heard}");
        assert!(store.is_draft(id));
    }
}

/// A copy that moves is named anew where it went: what the server says of the move is heard, though the
/// draft was saved since, or the copy would stay in Trash.
#[test]
fn a_draft_gone_on_with_while_it_moves_to_trash_leaves_nothing_there() {
    let mut store = store();
    let id = uploaded(&mut store);
    store.apply(&MailIntent::new(Action::Trash, [id]), at(10)).unwrap();
    let moved = store.claim(HOME, at(20)).remove(0);
    save(&mut store, "Saturday?", 21);
    store.answer(&moved, Outcome::Done { renamed: vec![(reference("D1"), reference("T1"))] }, at(22));
    assert!(store.is_draft(id), "it is as it was saved");
    let again = claim(&mut store, 30);
    saved_as(&mut store, &again, "D2", 31);
    assert_eq!(store.claim(HOME, at(31)), [let_go(&["T1"])]);
    assert!(store.is_draft(id));
}

/// Gmail keeps a draft in its Trash a draft of its kind: thrown away, one it refused is let go all
/// the same.
#[test]
fn a_refused_draft_thrown_away_where_mail_has_labels_is_let_go() {
    let mut store = store();
    let mut listing = work_listing();
    listing.push(RemoteMailbox::new(name("DRAFT"), MailboxRole::Drafts, "DRAFT"));
    store.replace_mailboxes(WORK, listing).unwrap();
    let draft = Draft::start(DraftId::new("D-2"), &Prefill::default(), store.account(WORK).unwrap());
    let id = store.save_draft(draft, None, stamp(0)).unwrap();
    let save = store.claim_saves(WORK, at(5)).remove(0);
    refused(&mut store, &save, 6);
    assert_eq!(store.refused_drafts().len(), 1);
    store.apply(&MailIntent::new(Action::Trash, [id]), at(9)).unwrap();
    assert_eq!(store.refused_drafts(), []);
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
    assert_eq!(store.claim(HOME, at(12)), [let_go(&["D1"])]);
    saved_as(&mut store, &second, "E1", 13);
    assert_eq!(store.server_copy(id).and_then(|copy| copy.reference.clone()), Some(reference("E1")));
    assert!(open_from(saved(&store.take_changes())).is_ok());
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
    assert_eq!(store.claim(HOME, at(8)), [let_go(&["D1"])]);

    // Taken back from the outbox, it is a draft again, and that copy is another's no more.
    let id = save(&mut store, "Friday?", 20);
    store.apply_changes(HOME, upserts(drafts(), vec![copy_in_drafts("D2", Some("D-1"), 21)])).unwrap();
    assert_eq!(named(&store, HOME, "D2"), id);
}

/// Ore closed before the answer came, the draft sent or thrown away moments before.
#[test]
fn a_copy_left_of_a_draft_gone_since_never_comes_back_once_ore_opens_again() {
    for answered_later in [false, true] {
        let mut store = listed();
        save(&mut store, "Friday?", 0);
        let unanswered = claim(&mut store, 5);
        store.discard_draft(&DraftId::new("D-1"), None, at(6));
        if answered_later {
            store.answer_save(&unanswered, SaveOutcome::Later, at(7));
        }

        let mut store = open_from(saved(&store.take_changes())).unwrap();
        store.apply_changes(HOME, account_changes(vec![copy_in_drafts("D1", Some("D-1"), 5)], vec![])).unwrap();
        assert_eq!(store.message_named(HOME, &reference("D1")), None, "answered: {answered_later}");
        assert_eq!(store.claim(HOME, at(60)), [let_go(&["D1"])], "answered: {answered_later}");
    }
}

#[test]
fn a_draft_whose_upload_was_answered_leaves_nothing_in_doubt() {
    let mut store = store();
    save(&mut store, "Friday?", 0);
    let first = claim(&mut store, 5);
    assert_eq!(store.take_changes().strays().count(), 1, "from the moment it is handed out");
    saved_as(&mut store, &first, "D1", 6);
    let changes = store.take_changes();
    assert_eq!((changes.strays().count(), changes.no_strays().count()), (0, 1), "its answer names its copy");

    save(&mut store, "Friday at noon?", 20);
    let second = claim(&mut store, 25);
    refused(&mut store, &second, 26);
    assert_eq!(store.take_changes().no_strays().count(), 1, "nor did one refused leave any");
}

#[test]
fn every_copy_the_tries_in_doubt_left_goes_whatever_the_last_was_answered() {
    let mut store = store();
    let id = save(&mut store, "Friday?", 0);
    for seconds in [5, 4_000] {
        let unanswered = claim(&mut store, seconds);
        store.answer_save(&unanswered, SaveOutcome::Later, at(seconds + 1));
    }
    let last = claim(&mut store, 9_000);
    saved_as(&mut store, &last, "D3", 9_001);
    let left = vec![copy_in_drafts("D1", Some("D-1"), 5), copy_in_drafts("D2", Some("D-1"), 4_000)];
    assert_eq!(store.apply_changes(HOME, account_changes(left, vec![])).unwrap().inserted, []);
    assert_eq!(named(&store, HOME, "D3"), id);
    assert_eq!(store.claim(HOME, at(9_002)), [let_go(&["D2", "D1"])]);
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
    let restored = open_from(saved.clone()).unwrap();
    assert_eq!(
        restored.upload(id).and_then(Upload::stage),
        Some(Stage::Due { at: at(5), tries: 1 }),
        "in doubt, made again at once"
    );

    saved.beside.uploads.push((MessageId(4040), going(0, 0, 5)));
    assert!(open_from(saved).is_err(), "an upload of no draft written here");
}

#[test]
fn a_draft_refused_is_still_refused_once_ore_opens_again() {
    let mut store = listed();
    let id = save(&mut store, "Friday?", 0);
    let first = claim(&mut store, 5);
    refused(&mut store, &first, 6);
    let restored = open_from(saved(&store.take_changes())).unwrap();
    assert_eq!(restored.upload(id), Some(&Upload::Refused { why: "Too large.".to_owned() }));
    assert_eq!(restored.requests_due(HOME), None);
}

#[test]
fn a_draft_deleted_for_good_never_comes_back_from_an_upload_in_doubt() {
    let mut store = store();
    let id = save(&mut store, "Friday?", 0);
    let unanswered = claim(&mut store, 5);
    store.answer_save(&unanswered, SaveOutcome::Later, at(6));
    delete_forever(&mut store, &[id], at(7));

    let drafts = SyncScope::Mailbox(name("Drafts"));
    store.apply_changes(HOME, upserts(drafts, vec![copy_in_drafts("D1", Some("D-1"), 5)])).unwrap();
    assert_eq!(store.message_named(HOME, &reference("D1")), None);
    assert_eq!(store.claim(HOME, at(8)), [let_go(&["D1"])]);
}

#[test]
fn a_draft_on_its_way_is_unsent_until_its_server_has_it_or_refuses_it() {
    let mut store = store();
    assert!(!store.has_unsent(HOME));
    save(&mut store, "Friday?", 0);
    assert!(store.has_unsent(HOME));
    let first = claim(&mut store, 5);
    assert!(store.has_unsent(HOME));
    refused(&mut store, &first, 6);
    assert!(!store.has_unsent(HOME), "it waits for the person");

    save(&mut store, "Saturday?", 10);
    let second = claim(&mut store, 15);
    saved_as(&mut store, &second, "D1", 16);
    assert!(!store.has_unsent(HOME));
}
