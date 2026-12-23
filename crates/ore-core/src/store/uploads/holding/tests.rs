use super::super::tests::{claim, draft, refused, save, saved_as, stamp};
use super::*;
use crate::store::sync::tests::{HOME, at, home_listing, store};
use crate::{Account, Directory, OutgoingAttachment, Provider, SaveOutcome};

/// HOME an account of `provider`'s.
fn store_of(provider: Provider) -> MailStore {
    let mut store = MailStore::new();
    store.add_account(Account::new(HOME, provider, "me@home.example", "Me"), Vec::new()).unwrap();
    store.replace_mailboxes(HOME, home_listing()).unwrap();
    store
}

fn film(bytes: usize) -> OutgoingAttachment {
    OutgoingAttachment {
        name: "film.mov".to_owned(),
        mime_type: "video/quicktime".to_owned(),
        data: vec![0; bytes].into(),
    }
}

/// HOME's draft saved at `seconds`, saying `text`, with `film` attached.
fn save_with(store: &mut MailStore, text: &str, film: &OutgoingAttachment, seconds: i64) -> MessageId {
    let draft = Draft { files: vec![film.clone()], ..draft(store, text) };
    store.save_draft(draft, None, stamp(seconds)).unwrap()
}

/// Five minutes of writing, a pause of a few seconds after every sentence, with `film` attached: how
/// many times the draft went up.
fn uploads_in_five_minutes(film: &OutgoingAttachment) -> usize {
    let mut store = store();
    let mut uploads = 0;
    for sentence in 0..25 {
        let now = sentence * 12;
        save_with(&mut store, &"A sentence. ".repeat(sentence as usize + 1), film, now);
        for save in store.claim_saves(HOME, at(now + 6)) {
            uploads += 1;
            saved_as(&mut store, &save, &format!("D{sentence}"), now + 7);
        }
    }
    uploads
}

#[test]
fn a_draft_goes_at_once_when_the_hold_ends_early_and_one_tried_already_keeps_its_wait() {
    let mut store = store();
    save(&mut store, "Friday?", 0);
    store.end_hold(at(1));
    let save = claim(&mut store, 1);
    store.end_hold(at(1));
    assert_eq!(store.requests_due(HOME), None, "on its way already");

    store.answer_save(&save, SaveOutcome::Later, at(2));
    let again = store.requests_due(HOME).unwrap();
    store.end_hold(at(3));
    assert_eq!(store.requests_due(HOME), Some(again), "the server is no nearer for the person's turning away");
}

#[test]
fn a_draft_with_a_large_file_isnt_uploaded_whole_at_every_pause() {
    assert_eq!(uploads_in_five_minutes(&film(10_000)), 25, "a light one goes at each");
    let film = film(20_000_000);
    let uploads = uploads_in_five_minutes(&film);
    assert!(uploads <= 3, "the same film uploaded {uploads} times in five minutes");
}

#[test]
fn who_never_stops_writing_has_the_draft_kept_on_the_server_all_the_same() {
    // Saved every five seconds while the person types on, a draft never has five seconds to itself.
    for (bytes, longest) in [(1_000, 60), (20_000_000, 420)] {
        let (mut store, film) = (store(), film(bytes));
        let uploaded = (0..=longest).step_by(5).find(|&now| {
            save_with(&mut store, &format!("{now} seconds in"), &film, now);
            !store.claim_saves(HOME, at(now + 4)).is_empty()
        });
        assert!(uploaded.is_some(), "{bytes} bytes: not once in {longest} s");
        assert!(uploaded.unwrap() >= longest / 2, "{bytes} bytes: nor sooner than it has to, at {uploaded:?} s");
    }
}

#[test]
fn a_draft_the_person_is_done_with_goes_at_once_and_one_they_may_come_back_to_waits() {
    let (mut store, film) = (store(), film(20_000_000));
    save_with(&mut store, "Our film", &film, 0);
    store.end_hold(at(10));
    assert_eq!(store.claim_saves(HOME, at(10)), [], "turning from Ore for a moment sends no film");
    store.finish_draft(&DraftId::new("D-1"), at(20));
    assert_eq!(claim(&mut store, 20).copy.text, "Our film");
}

#[test]
fn a_draft_finished_while_an_earlier_save_is_on_its_way_goes_as_soon_as_that_is_answered() {
    let (mut store, film) = (store(), film(20_000_000));
    save_with(&mut store, "Our film", &film, 0);
    let first = claim(&mut store, 300);
    save_with(&mut store, "Our film, from Friday", &film, 310);
    store.finish_draft(&DraftId::new("D-1"), at(311));
    assert_eq!(store.claim_saves(HOME, at(312)), [], "one upload of a draft at a time");
    saved_as(&mut store, &first, "D1", 330);
    assert_eq!(claim(&mut store, 330).copy.text, "Our film, from Friday");
}

#[test]
fn a_finished_draft_taken_up_again_waits_for_the_writing_again() {
    let (mut store, film) = (store(), film(20_000_000));
    save_with(&mut store, "Our film", &film, 0);
    store.finish_draft(&DraftId::new("D-1"), at(1));
    save_with(&mut store, "Our film, from Friday", &film, 2);
    assert_eq!(store.claim_saves(HOME, at(30)), []);
}

#[test]
fn a_draft_larger_than_its_service_takes_is_never_sent_there_and_says_why() {
    let mut store = store_of(Provider::Gmail);
    let id = save(&mut store, "Our film", 0);
    let first = claim(&mut store, 5);
    let film = film(30_000_000);
    save_with(&mut store, "Our film", &film, 7);
    saved_as(&mut store, &first, "D1", 8);
    let why = "Its files come to more than the 25 MB Gmail takes in one message.".to_owned();
    assert_eq!(store.upload(id), Some(&Upload::Refused { why }));
    assert!(store.server_copy(id).is_some(), "the copy from before the film stays there");
    for now in [10, 20, 30] {
        save_with(&mut store, &format!("Our film, {now}"), &film, now);
        assert_eq!(store.claim_saves(HOME, at(now + 600)), []);
    }
    assert!(!store.has_unsent(HOME), "and closing Ore waits for nothing");

    save(&mut store, "No film then", 700);
    assert_eq!(claim(&mut store, 705).copy.text, "No film then");
}

#[test]
fn a_server_whose_limit_an_administrator_sets_is_asked_once() {
    let mut store = store_of(Provider::Microsoft(Directory::Organization));
    let film = film(40_000_000);
    let id = save_with(&mut store, "Our film", &film, 0);
    let first = claim(&mut store, 300);
    refused(&mut store, &first, 301);
    save_with(&mut store, "Our film, from Friday", &film, 310);
    assert_eq!(store.upload(id), Some(&Upload::Refused { why: "Too large.".to_owned() }), "what it said stands");
    save(&mut store, "No film then", 320);
    assert_eq!(claim(&mut store, 325).copy.text, "No film then");
}
