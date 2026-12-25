use std::path::PathBuf;
use std::sync::Arc;

use ore_core::{AccountId, Address, Answer, Doubt, Draft, DraftId, Missing, OutgoingAttachment, Prefill};
use rune::Runtime;

use super::Quit;
use crate::files::Place;
use crate::files::expect;
use crate::leaving::send;
use crate::tests::{Host, added, click, file, message, only, read_original, says, settle, type_text, window};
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

/// A window with "Plans" to Ploy in it, its file on its way, which the person sent.
fn sent_with_a_file_to_come() -> Runtime<Host> {
    let mut rt = window();
    let plans =
        Prefill { to: vec![Address::email("ploy@ore.example")], subject: "Plans".to_owned(), ..Prefill::default() };
    rt.update(|host, _| {
        assert!(open(host, Request::New(Box::new(plans))));
        attach_from(host, "/plans.pdf");
        send(host, host.dock.composers()[0].id);
    });
    settle(&mut rt);
    rt
}

/// The file attached last came as `read`.
fn came(rt: &mut Runtime<Host>, read: Result<OutgoingAttachment, Unattached>) {
    rt.update(|host, _| {
        let batch = host.file_reads.last().unwrap().0;
        attach(host, batch, 0, read, 1.0);
    });
    settle(rt);
}

/// The one draft kept, `D-1`.
fn kept(rt: &Runtime<Host>) -> Option<&Draft> {
    rt.state.store.draft(rt.state.store.draft_message(&DraftId::new("D-1"))?)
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
fn what_is_written_is_kept_as_it_stands_before_quitting_and_stays_open() {
    let mut rt = window();
    rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
    settle(&mut rt);
    type_text(&mut rt, "ploy@ore.example");
    assert!(kept(&rt).is_none(), "typed a moment ago");
    assert!(quit(&mut rt));
    assert_eq!(kept(&rt).unwrap().to, "ploy@ore.example", "for the app to see on the disk before it goes");
    assert_eq!(only(&rt).draft.to, "ploy@ore.example", "should the person stay, they go on");
    type_text(&mut rt, ", mika@ore.example");
    assert!(quit(&mut rt));
    assert!(kept(&rt).unwrap().to.ends_with("mika@ore.example"));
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

#[test]
fn a_message_sent_that_waits_for_its_files_goes_before_quitting() {
    let mut rt = sent_with_a_file_to_come();
    assert!(!quit(&mut rt));
    assert!(says(&rt, "Sending your message before quitting…") && says(&rt, "It goes once its files are attached."));
    assert!(says(&rt, "If you quit now, it isn’t sent, and stays in Drafts without them."));
    assert_eq!(answer(&mut rt), None);
    assert!(!quit(&mut rt), "asked again, it waits still");

    came(&mut rt, Ok(file("plans.pdf", "application/pdf")));
    assert!(matches!(&rt.state.sent[..], [sent] if sent.files.len() == 1), "it went");
    assert_eq!(answer(&mut rt), Some(Quit::GoOn), "for the app to wait for what is on its way");
    assert!(quit(&mut rt));
}

#[test]
fn a_reply_sent_that_waits_for_its_original_goes_before_quitting() {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| {
        assert!(open(host, Request::Answer(lunch, Answer::Reply)));
        send(host, host.dock.composers()[0].id);
    });
    settle(&mut rt);
    assert!(!quit(&mut rt));
    assert!(says(&rt, "It goes once the original message is here."));
    rt.update(|host, _| read_original(host, host.reads[0].0, "Lunch?".to_owned()));
    settle(&mut rt);
    assert_eq!((rt.state.sent.len(), answer(&mut rt)), (1, Some(Quit::GoOn)));
}

#[test]
fn a_message_sent_whose_file_couldnt_be_attached_stays_and_calls_quitting_off() {
    let mut rt = sent_with_a_file_to_come();
    assert!(!quit(&mut rt));
    came(&mut rt, Err(Unattached::Unreadable("plans.pdf".to_owned())));
    assert!(rt.state.sent.is_empty() && says(&rt, "Couldn’t read “plans.pdf”, so it isn’t attached."));
    assert_eq!(answer(&mut rt), Some(Quit::Stay));
}

#[test]
fn quitting_waits_for_what_a_message_asks_before_it_goes_and_not_to_send_it_is_not_to_quit() {
    for sends in [true, false] {
        let mut rt = sent_with_a_file_to_come();
        rt.update(|host, _| host.dock.writing_mut(host.dock.composers()[0].id).unwrap().draft.subject.clear());
        assert!(!quit(&mut rt));
        rt.update(|host, _| {
            // The person stops the file: nothing is in the message then.
            let batch = host.file_reads[0].0;
            let writing = host.dock.writing_mut(batch.composer).unwrap();
            assert!(writing.stop(batch.attempt, 0, 1.0).is_empty());
            crate::leaving::go_on_leaving(host, batch.composer);
        });
        settle(&mut rt);
        assert!(says(&rt, "Send without a subject or text?"));
        assert_eq!(answer(&mut rt), None);
        click(&mut rt, if sends { "composer-1-send-anyway-confirm" } else { "composer-1-send-anyway-cancel" });
        assert_eq!(answer(&mut rt), Some(if sends { Quit::GoOn } else { Quit::Stay }));
        assert_eq!(rt.state.sent.len(), usize::from(sends));
    }
}

#[test]
fn not_quitting_leaves_a_message_sent_to_go_all_the_same() {
    let mut rt = sent_with_a_file_to_come();
    assert!(!quit(&mut rt));
    click(&mut rt, "composer-1-once-ready-stay");
    assert_eq!(answer(&mut rt), Some(Quit::Stay));
    assert_eq!(answer(&mut rt), None, "said once");
    assert!(says(&rt, "Your message goes once they’re attached."), "it says no more of quitting");
    came(&mut rt, Ok(file("plans.pdf", "application/pdf")));
    assert_eq!(rt.state.sent.len(), 1);
}

#[test]
fn quitting_now_keeps_a_message_sent_in_drafts_saying_what_it_lacks() {
    let mut rt = sent_with_a_file_to_come();
    assert!(kept(&rt).is_some(), "in Drafts since it was sent, should the system go on without Ore");
    assert!(!quit(&mut rt));
    click(&mut rt, "composer-1-once-ready-quit");
    assert_eq!(answer(&mut rt), Some(Quit::GoOn));
    assert!(rt.state.sent.is_empty() && quit(&mut rt));
    let draft = kept(&rt).expect("in Drafts");
    assert_eq!(draft.left_out.files, Missing::Named(vec!["plans.pdf".to_owned()]));
    let account = rt.state.store.account(draft.account).unwrap();
    assert!(matches!(draft.doubts(account).next(), Some(Doubt::Incomplete(_))), "asked about once it is sent");
}

#[test]
fn quitting_now_asks_about_a_message_sent_that_is_kept_nowhere() {
    let mut rt = kept_nowhere();
    rt.update(|host, _| {
        let id = host.dock.composers()[0].id;
        *host.dock.edit_mut(id, crate::Field::To).unwrap() = rune::TextEdit::new("ploy@ore.example".to_owned());
        host.dock.writing_mut(id).unwrap().typed(crate::Field::To, 1.0);
        attach_from(host, "/plans.pdf");
        send(host, id);
    });
    settle(&mut rt);
    assert!(!quit(&mut rt), "it goes all the same, so it is waited for");
    assert!(says(&rt, "If you quit now, it isn’t sent."));
    click(&mut rt, "composer-1-once-ready-quit");
    assert!(rt.find("composer-1-close-confirm").is_some());
    assert_eq!(answer(&mut rt), None);
    click(&mut rt, "composer-1-close-confirm");
    assert_eq!(answer(&mut rt), Some(Quit::GoOn));
}
