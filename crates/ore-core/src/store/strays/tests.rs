use crate::store::sync::tests::{HOME, WORK, at, header, home_listing, inbox, listed, name, named, reference, upserts};
use crate::store::tests::{open_from, saved};
use crate::{
    Account, Action, ChangeSet, Directory, Draft, DraftId, DraftSave, Flags, Header, MailIntent, MailStore,
    MailboxRole, Outcome, OutgoingAttachment, Prefill, Provider, RemoteMailbox, RemoteRef, SaveOutcome, SyncScope,
    UploadTry, Work, fixture,
};

fn drafts() -> SyncScope {
    SyncScope::Mailbox(name("Drafts"))
}

/// HOME's draft "D-1" uploaded at 5 and thrown away, the answer to its upload lost at 6.
fn in_doubt() -> MailStore {
    let mut store = listed();
    let draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(HOME).unwrap());
    store.save_draft(draft, None, fixture::stamp(at(0))).unwrap();
    let save = store.claim_saves(HOME, at(5)).remove(0);
    store.discard_draft(&DraftId::new("D-1"), None, at(6));
    store.answer_save(&save, SaveOutcome::Later, at(6));
    store
}

/// The try whose answer was lost [`in_doubt`].
fn lost() -> UploadTry {
    let message_id = fixture::stamp(at(0)).message_id("me@home.example");
    UploadTry { account: HOME, draft: DraftId::new("D-1"), message_id }
}

/// Whether a copy of "D-1" the server lists in HOME's Drafts shows here.
fn shows_a_copy(store: &mut MailStore) -> bool {
    let copy = Header {
        flags: Flags::SEEN.union(Flags::DRAFT),
        draft_id: Some(DraftId::new("D-1")),
        ..header("D1", &["Drafts"], 5)
    };
    store.apply_changes(HOME, upserts(drafts(), vec![copy])).unwrap();
    store.message_named(HOME, &reference("D1")).is_some()
}

#[test]
fn a_copy_with_the_drafts_id_was_written_elsewhere_once_drafts_was_read_long_enough_after() {
    let mut store = in_doubt();
    store.settle_strays(HOME, &drafts(), at(3_605));
    assert!(!shows_a_copy(&mut store.clone()), "it may be yet to show");
    store.settle_strays(HOME, &inbox(), at(3_606));
    store.settle_strays(WORK, &SyncScope::Account, at(3_606));
    assert!(!shows_a_copy(&mut store.clone()), "Drafts itself wasn't read");

    let mut whole = store.clone();
    for (store, scope) in [(&mut store, drafts()), (&mut whole, SyncScope::Account)] {
        store.take_changes();
        store.settle_strays(HOME, &scope, at(3_606));
        assert_eq!(store.take_changes().no_strays().collect::<Vec<_>>(), [&lost()]);
        assert!(shows_a_copy(store), "{scope:?}");
    }
}

#[test]
fn a_draft_whose_upload_is_on_its_way_is_never_settled() {
    let mut store = listed();
    let draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(HOME).unwrap());
    let id = store.save_draft(draft, None, fixture::stamp(at(0))).unwrap();
    store.claim_saves(HOME, at(5));
    store.settle_strays(HOME, &drafts(), at(90_000));
    assert!(shows_a_copy(&mut store));
    assert_eq!(named(&store, HOME, "D1"), id, "it got there");
}

#[test]
fn an_account_removed_takes_what_was_in_doubt_with_it() {
    let mut store = in_doubt();
    store.take_changes();
    store.remove_account(HOME).unwrap();
    let changes = store.take_changes();
    assert_eq!(changes.no_strays().collect::<Vec<_>>(), [&lost()]);
}

#[test]
fn what_is_in_doubt_is_so_for_an_account_that_is_here() {
    let mut kept = saved(&in_doubt().take_changes());
    assert_eq!(kept.beside.strays, [(lost(), at(6))]);
    assert!(!shows_a_copy(&mut open_from(kept.clone()).unwrap()));
    kept.beside.accounts.retain(|(account, _)| account.id != HOME);
    kept.beside.progress.clear();
    assert!(open_from(kept).is_err());
}

/// HOME's draft "D-1" as saved at `last`, uploaded as "D2", with the answer to a try at uploading it as
/// saved at 0 lost: what that one left in Drafts, listed as "D1".
fn saved_twice(last: i64) -> (MailStore, Header) {
    let mut store = listed();
    let draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(HOME).unwrap());
    store.save_draft(draft.clone(), None, fixture::stamp(at(0))).unwrap();
    let lost = store.claim_saves(HOME, at(5)).remove(0);
    store.answer_save(&lost, SaveOutcome::Later, at(6));
    if last > 0 {
        store.save_draft(draft, None, fixture::stamp(at(last))).unwrap();
    }
    let save = store.claim_saves(HOME, at(1_000)).remove(0);
    store.answer_save(&save, SaveOutcome::Saved(reference("D2").into()), at(1_000));
    let left = Header { received: at(0), ..copy_of("D1", &message_id_of(&lost), true) };
    (store, left)
}

/// Each call `store` has for HOME's server, and what of.
fn asks(store: &mut MailStore) -> Vec<(Work, Vec<RemoteRef>)> {
    store.claim(HOME, at(2_000)).into_iter().map(|call| (call.work, call.references)).collect()
}

#[test]
fn an_earlier_save_left_on_the_server_goes_with_the_draft() {
    for (last, goes) in [(60, true), (0, false)] {
        let (mut store, left) = saved_twice(last);
        let gone = ChangeSet { vanished: vec![reference("D2")], ..upserts(drafts(), vec![left]) };
        store.apply_changes(HOME, gone).unwrap();
        assert_eq!(store.draft_message(&DraftId::new("D-1")), None, "it was deleted elsewhere");
        let shows = store.message_named(HOME, &reference("D1")).is_some();
        assert_eq!(shows, !goes, "what may be all there is of the last save stays");
        let let_go = goes.then(|| (Work::LetGo(None), vec![reference("D1")]));
        assert_eq!(asks(&mut store), Vec::from_iter(let_go));
    }
}

#[test]
fn a_save_left_on_the_server_is_no_draft_of_its_own_while_the_drafts_copy_may_be_moving() {
    let (mut store, left) = saved_twice(0);
    let id = named(&store, HOME, "D2");
    store.apply(&MailIntent::one(Action::Trash, id), at(1_001)).unwrap();
    assert_eq!(asks(&mut store).len(), 1);
    store.lose_answers(HOME, at(2_000));
    let moved = ChangeSet { vanished: vec![reference("D2")], ..upserts(drafts(), vec![left]) };
    store.apply_changes(HOME, moved).unwrap();
    assert_eq!(store.message_named(HOME, &reference("D1")), None);
    assert_eq!(store.draft_message(&DraftId::new("D-1")), Some(id), "it is where the person put it");
    assert_eq!(asks(&mut store), [(Work::LetGo(None), vec![reference("D1")])]);
}

/// HOME on a server that changes drafts in place, "D-1" written there, carrying `files`.
fn outlook(files: Vec<OutgoingAttachment>) -> MailStore {
    let mut store = MailStore::new();
    let outlook = Account::new(HOME, Provider::Microsoft(Directory::Personal), "me@home.example", "Me");
    store.add_account(outlook, Vec::new()).unwrap();
    let sent = RemoteMailbox::new(name("Sent"), MailboxRole::Sent, "Sent");
    store.replace_mailboxes(HOME, [home_listing(), vec![sent]].concat()).unwrap();
    let draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(HOME).unwrap());
    store.save_draft(Draft { files, ..draft }, None, fixture::stamp(at(0))).unwrap();
    store
}

/// [`outlook`], `tries` tries at uploading "D-1" lost, each a day after the last: the next try, handed out.
fn in_place(tries: i64) -> (MailStore, DraftSave) {
    let mut store = outlook(Vec::new());
    for day in 1..=tries {
        let lost = store.claim_saves(HOME, at(day * 86_400)).remove(0);
        store.answer_save(&lost, SaveOutcome::Later, at(day * 86_400));
    }
    let next = store.claim_saves(HOME, at((tries + 1) * 86_400)).remove(0);
    (store, next)
}

/// The copy `reference` a try sent with `message_id` left in Drafts, with the draft's id where its
/// server keeps that.
fn copy_of(try_reference: &str, message_id: &str, names_draft: bool) -> Header {
    Header {
        flags: Flags::SEEN.union(Flags::DRAFT),
        message_id: Some(format!("<{message_id}>")),
        draft_id: names_draft.then(|| DraftId::new("D-1")),
        ..header(try_reference, &["Drafts"], 5)
    }
}

fn message_id_of(save: &DraftSave) -> String {
    save.stamp_of_try().message_id(&save.copy.from.email)
}

#[test]
fn where_drafts_change_in_place_a_copy_is_known_by_the_try_that_left_it() {
    for names_draft in [true, false] {
        let (mut store, second) = in_place(1);
        let first = DraftSave { tries: 1, ..second.clone() };
        assert_ne!(message_id_of(&first), message_id_of(&second));
        store.answer_save(&second, SaveOutcome::Saved(reference("D2").into()), at(200_000));

        let left = copy_of("D1", &message_id_of(&first), names_draft);
        store.apply_changes(HOME, upserts(drafts(), vec![left])).unwrap();
        assert_eq!(store.message_named(HOME, &reference("D1")), None, "a try's that was lost: {names_draft}");
        let calls = store.claim(HOME, at(200_000));
        assert_eq!(
            calls.iter().map(|call| (&call.work, &call.references[..])).collect::<Vec<_>>(),
            [(&Work::LetGo(None), &[reference("D1")][..])]
        );
    }
}

/// Written on elsewhere, it keeps the draft's id and its own Message-ID, and is one no more.
#[test]
fn where_drafts_change_in_place_a_copy_whose_try_was_answered_is_no_stray_while_another_is_in_doubt() {
    let (mut store, second) = in_place(1);
    store.answer_save(&second, SaveOutcome::Saved(reference("D2").into()), at(200_000));
    store.discard_draft(&DraftId::new("D-1"), None, at(200_001));
    let let_go = store.claim(HOME, at(200_001)).remove(0);
    store.answer(&let_go, Outcome::Elsewhere, at(200_002));

    let written_on = copy_of("D2", &message_id_of(&second), true);
    store.apply_changes(HOME, upserts(drafts(), vec![written_on])).unwrap();
    assert!(store.message_named(HOME, &reference("D2")).is_some());
    assert_eq!(store.claim(HOME, at(300_000)), []);
}

#[test]
fn a_try_yet_to_be_answered_got_there_when_its_copy_is_listed() {
    for names_draft in [true, false] {
        let (mut store, first) = in_place(0);
        let there = copy_of("D1", &message_id_of(&first), names_draft);
        store.apply_changes(HOME, upserts(drafts(), vec![there])).unwrap();
        let id = named(&store, HOME, "D1");
        assert_eq!(store.draft(id).map(|draft| &draft.id), Some(&DraftId::new("D-1")), "{names_draft}");
        store.answer_save(&first, SaveOutcome::Saved(reference("D1").into()), at(86_401));
        assert_eq!(store.upload(id), None);
        assert_eq!(store.claim(HOME, at(90_000)), [], "it is the draft's copy");
    }
}

/// Known by its name from the moment it is listed, it is no stray whatever another device writes in it since.
#[test]
fn where_drafts_change_in_place_a_copy_once_found_is_told_by_its_name_alone() {
    let (mut store, second) = in_place(1);
    let first = DraftSave { tries: 1, ..second.clone() };
    let there = copy_of("D1", &message_id_of(&first), true);
    store.apply_changes(HOME, upserts(drafts(), vec![there.clone()])).unwrap();
    assert_eq!(store.draft(named(&store, HOME, "D1")).map(|draft| &draft.id), Some(&DraftId::new("D-1")));

    store.answer_save(&second, SaveOutcome::Saved(reference("D2").into()), at(200_000));
    let let_go = store.claim(HOME, at(200_000)).remove(0);
    assert_eq!(let_go.references, [reference("D1")]);
    store.answer(&let_go, Outcome::Elsewhere, at(200_001));
    store.apply_changes(HOME, upserts(drafts(), vec![there])).unwrap();
    assert!(store.message_named(HOME, &reference("D1")).is_some());
    assert_eq!(store.claim(HOME, at(300_000)), []);
}

#[test]
fn a_copy_listed_before_its_upload_was_lost_is_in_doubt_no_more() {
    let (mut store, first) = in_place(0);
    store.apply_changes(HOME, upserts(drafts(), vec![copy_of("D1", &message_id_of(&first), true)])).unwrap();
    store.take_changes();
    store.answer_save(&first, SaveOutcome::Later, at(86_401));
    assert_eq!(store.take_changes().strays().count(), 0);
}

/// [`outlook`], the answer to the one try at uploading "D-1" lost: the try.
fn lost_in_place(files: Vec<OutgoingAttachment>) -> (MailStore, DraftSave) {
    let mut store = outlook(files);
    let lost = store.claim_saves(HOME, at(200_000)).remove(0);
    store.answer_save(&lost, SaveOutcome::Later, at(200_000));
    (store, lost)
}

/// Whether "D-1" is still to be uploaded, having waited for long.
fn uploads_again(store: &mut MailStore) -> bool {
    !store.claim_saves(HOME, at(900_000)).is_empty()
}

#[test]
fn a_copy_found_of_the_latest_save_answers_its_upload() {
    let (mut store, lost) = lost_in_place(Vec::new());
    let mut elsewhere = in_doubt();
    let draft = Draft::start(DraftId::new("D-2"), &Prefill::default(), elsewhere.account(HOME).unwrap());
    elsewhere.save_draft(draft, None, fixture::stamp(at(7))).unwrap();
    let lost_there = elsewhere.claim_saves(HOME, at(100)).remove(0);
    elsewhere.answer_save(&lost_there, SaveOutcome::Later, at(100));

    for (store, lost, draft) in [(&mut store, lost, "D-1"), (&mut elsewhere, lost_there, "D-2")] {
        let draft = DraftId::new(draft);
        let there = Header { draft_id: Some(draft.clone()), ..copy_of("D1", &message_id_of(&lost), true) };
        store.apply_changes(HOME, upserts(drafts(), vec![there])).unwrap();
        assert_eq!(store.draft_message(&draft), Some(named(store, HOME, "D1")));
        assert!(!uploads_again(store), "{draft:?}");
        assert_eq!(store.claim(HOME, at(900_000)), [], "{draft:?}");
    }
}

/// Saved again here since, what is there says less than the draft does.
#[test]
fn a_copy_found_of_an_earlier_save_gives_way_to_the_next() {
    let (mut store, lost) = lost_in_place(Vec::new());
    let draft = store.draft(lost.message).unwrap().clone();
    store.save_draft(draft, None, fixture::stamp(at(200_001))).unwrap();
    store.apply_changes(HOME, upserts(drafts(), vec![copy_of("D1", &message_id_of(&lost), true)])).unwrap();
    let next = store.claim_saves(HOME, at(900_000)).remove(0);
    store.answer_save(&next, SaveOutcome::Saved(reference("D2").into()), at(900_000));
    assert_eq!(store.claim(HOME, at(900_000)).remove(0).references, [reference("D1")]);
}

/// Outlook has a draft before it has the files of a large one.
#[test]
fn a_copy_found_that_may_lack_the_files_is_no_answer() {
    let file = OutgoingAttachment { name: "Menu.pdf".to_owned(), mime_type: String::new(), data: vec![7; 9].into() };
    let (mut store, lost) = lost_in_place(vec![file]);
    store.apply_changes(HOME, upserts(drafts(), vec![copy_of("D1", &message_id_of(&lost), true)])).unwrap();
    assert!(uploads_again(&mut store));
}

/// It was the whole of the draft here before it was anything else.
#[test]
fn what_another_device_made_of_a_copy_before_it_was_found_takes_the_drafts_place() {
    let (store, lost) = lost_in_place(Vec::new());
    let there = copy_of("D1", &message_id_of(&lost), false);
    let written_on = Header { revised: true, preview: "Written on".to_owned(), ..there.clone() };
    let sent = Header { flags: Flags::SEEN, mailboxes: vec![name("Sent")], ..there };
    for (found, folder) in [(written_on, "Drafts"), (sent, "Sent")] {
        let mut store = store.clone();
        store.apply_changes(HOME, upserts(SyncScope::Mailbox(name(folder)), vec![found.clone()])).unwrap();
        assert_eq!(store.draft_message(&DraftId::new("D-1")), None, "{folder}");
        assert_eq!(store.message(named(&store, HOME, "D1")).unwrap().preview, found.preview, "{folder}");
        assert!(!uploads_again(&mut store), "{folder}");
        assert_eq!(store.claim(HOME, at(900_000)), [], "{folder}: it stays where it is, as it is");
    }
}

#[test]
fn what_another_device_made_of_a_copy_is_kept_though_the_draft_here_is_gone_or_was_saved_again() {
    let (store, lost) = lost_in_place(Vec::new());
    let written_on = Header { revised: true, ..copy_of("D1", &message_id_of(&lost), false) };
    let mut gone = store.clone();
    gone.discard_draft(&DraftId::new("D-1"), None, at(200_001));
    let mut saved_again = store;
    let draft = saved_again.draft(lost.message).unwrap().clone();
    saved_again.save_draft(draft, None, fixture::stamp(at(200_001))).unwrap();
    for (mut store, uploads) in [(gone, false), (saved_again, true)] {
        store.apply_changes(HOME, upserts(drafts(), vec![written_on.clone()])).unwrap();
        assert!(store.draft(named(&store, HOME, "D1")).is_none());
        assert_eq!(uploads_again(&mut store), uploads);
        assert_eq!(store.claim(HOME, at(900_000)), []);
    }
}
