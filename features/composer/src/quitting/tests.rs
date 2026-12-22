use std::path::PathBuf;
use std::sync::Arc;

use ore_core::{AccountId, Answer, DraftId, OutgoingAttachment, Prefill};
use rune::Runtime;

use super::Quit;
use crate::files::expect;
use crate::tests::{Host, added, click, message, only, read_original, settle, type_text, window};
use crate::writing::Place;
use crate::{Request, Unattached, attach, follow_reader, may_quit, open, quit_answered};

/// The account [`kept_nowhere`] adds, which has no Drafts: what is written from it is kept nowhere.
const NO_DRAFTS: AccountId = AccountId(8);

/// A window with "Plans" written in it from [`NO_DRAFTS`].
fn kept_nowhere() -> Runtime<Host> {
    let mut rt = window();
    rt.update(|host, _| {
        assert_eq!(added(host, NO_DRAFTS.0, false), NO_DRAFTS);
        write_plans(host);
    });
    settle(&mut rt);
    rt
}

fn write_plans(host: &mut Host) {
    let plans = Prefill { account: Some(NO_DRAFTS), subject: "Plans".to_owned(), ..Prefill::default() };
    assert!(open(host, Request::New(Box::new(plans))));
}

/// Attaches the file at `path` to the one composer open, which the host is yet to read.
fn attach_from(host: &mut Host, path: &str) {
    let id = host.dock.composers()[0].id;
    expect(host, id, vec![PathBuf::from(path)], Place::Files);
}

/// Asks to quit, and gives back whether the app may.
fn quit(rt: &mut Runtime<Host>) -> bool {
    let mut may = false;
    rt.update(|host, _| may = may_quit(host));
    settle(rt);
    may
}

/// What came of the question quitting waits on, as the app asks each time it polls.
fn answer(rt: &mut Runtime<Host>) -> Option<Quit> {
    let mut came = None;
    rt.update(|host, _| came = quit_answered(host));
    came
}

#[test]
fn nothing_is_asked_where_all_that_is_written_is_kept() {
    let mut rt = window();
    rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
    settle(&mut rt);
    type_text(&mut rt, "ploy@ore.example");
    assert!(quit(&mut rt));
    assert_eq!(answer(&mut rt), None, "nor is anything waited for");
}

#[test]
fn a_message_kept_nowhere_is_asked_about_and_quitting_waits_for_the_answer() {
    let mut rt = kept_nowhere();
    click(&mut rt, "composer-1-minimize");
    assert!(!quit(&mut rt));
    assert!(rt.find("composer-1-close-confirm").is_some(), "in front, whatever it was minimized to");
    assert_eq!(answer(&mut rt), None);

    click(&mut rt, "composer-1-close-cancel");
    assert_eq!(answer(&mut rt), Some(Quit::Stay));
    assert_eq!(only(&rt).draft.subject, "Plans");
    assert_eq!(answer(&mut rt), None, "said once");

    assert!(!quit(&mut rt), "asked anew");
    click(&mut rt, "composer-1-close-confirm");
    assert_eq!(answer(&mut rt), Some(Quit::GoOn));
    assert!(quit(&mut rt));
}

#[test]
fn each_message_quitting_would_lose_is_asked_about_in_turn() {
    let mut rt = kept_nowhere();
    rt.update(|host, _| write_plans(host));
    settle(&mut rt);
    for composer in ["composer-1", "composer-2"] {
        assert!(!quit(&mut rt));
        click(&mut rt, &format!("{composer}-close-confirm"));
        assert_eq!(answer(&mut rt), Some(Quit::GoOn));
    }
    assert!(quit(&mut rt));
}

#[test]
fn files_still_on_their_way_are_waited_for_and_quitting_goes_on_once_they_have_come() {
    let mut rt = window();
    rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
    settle(&mut rt);
    type_text(&mut rt, "ploy@ore.example");
    rt.update(|host, _| attach_from(host, "/plans.pdf"));
    assert!(!quit(&mut rt));
    assert!(rt.find("composer-1-close-without-files-confirm").is_some());

    rt.update(|host, _| {
        let batch = host.file_reads[0].0;
        let (name, mime_type) = ("plans.pdf".to_owned(), "application/pdf".to_owned());
        attach(host, batch, 0, Ok(OutgoingAttachment { name, mime_type, data: Arc::from(&b"plans"[..]) }), 1.0);
    });
    assert_eq!(answer(&mut rt), Some(Quit::GoOn), "nothing is lost any more");
    let kept = rt.state.store.draft_message(&DraftId::new("D-1")).unwrap();
    assert_eq!(rt.state.store.draft(kept).unwrap().files.len(), 1, "kept with its file");
}

#[test]
fn a_file_that_couldnt_be_attached_calls_quitting_off_for_the_person_to_read_so() {
    let mut rt = window();
    rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
    settle(&mut rt);
    type_text(&mut rt, "ploy@ore.example");
    rt.update(|host, _| attach_from(host, "/plans.pdf"));
    assert!(!quit(&mut rt));

    rt.update(|host, _| {
        let batch = host.file_reads[0].0;
        attach(host, batch, 0, Err(Unattached::Unreadable("plans.pdf".to_owned())), 1.0);
    });
    settle(&mut rt);
    assert_eq!(answer(&mut rt), Some(Quit::Stay), "gone, the message would be without a file they never knew it lost");
    assert!(rt.find("composer-1-alert-dialog").is_some());

    click(&mut rt, "composer-1-alert-ok");
    assert!(quit(&mut rt), "read, nothing more is lost by it");
}

#[test]
fn an_answer_waiting_for_its_conversation_comes_to_the_corner_to_ask() {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| {
        host.reading = host.store.conversation(lunch);
        assert!(open(host, Request::Answer(lunch, Answer::Reply)));
        let id = host.reads[0].0;
        read_original(host, id, "Lunch?".to_owned());
    });
    settle(&mut rt);
    type_text(&mut rt, "Friday works.");
    rt.update(|host, _| {
        attach_from(host, "/menu.pdf");
        host.reading.clear();
        follow_reader(host);
    });
    settle(&mut rt);
    assert!(!quit(&mut rt));
    assert!(rt.find("composer-1-panel").is_some() && rt.find("composer-1-close-without-files-confirm").is_some());
}

#[test]
fn a_composer_that_comes_over_the_one_asked_about_calls_quitting_off() {
    let mut rt = kept_nowhere();
    assert!(!quit(&mut rt));
    rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
    settle(&mut rt);
    assert_eq!(answer(&mut rt), Some(Quit::Stay));
    assert_eq!(rt.state.dock.composers().len(), 2, "with nothing lost");
}
