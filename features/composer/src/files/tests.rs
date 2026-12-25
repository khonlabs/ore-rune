use std::path::PathBuf;
use std::sync::Arc;

use ore_ai::AskId;
use ore_core::{DraftId, Missing, OutgoingAttachment, OutgoingMessage};
use rune::{ClipboardContent, Key, Runtime};

use super::said;
use crate::assist::{Event, Job, Kind, step};
use crate::tests::{
    Host, asked, can_send, click, command, drop_on, file, only, says, settle, texts, type_text, writing_new,
};
use crate::writing::Field;
use crate::{Request, Unattached, assisted, attach};

/// A new message saying `words`, the keyboard after them.
fn saying(words: &str) -> Runtime<Host> {
    let mut rt = writing_new();
    let id = rt.state.dock.composers()[0].id;
    rt.update(|host, _| host.dock.writing_mut(id).unwrap().focus(Field::Body));
    settle(&mut rt);
    type_text(&mut rt, words);
    rt
}

/// The host read `file`, the only one of the batch it was given last.
fn comes(rt: &mut Runtime<Host>, file: OutgoingAttachment) {
    let (batch, _) = *rt.state.file_reads.last().expect("files being read");
    rt.update(|host, tx| attach(host, batch, 0, Ok(file), tx.clock()));
    settle(rt);
}

#[test]
fn a_picture_that_comes_late_goes_where_it_was_dropped_and_takes_no_words_selected_since() {
    let mut rt = saying("Our trip to Chiang Mai");
    drop_on(&mut rt, "composer-1-body", &["/Volumes/Far/doi.jpg"]);
    // While it is read from a server far away, the person goes on, and selects all to make it bold.
    type_text(&mut rt, " was lovely");
    command(&mut rt, Key::Command('a'), false, false);
    command(&mut rt, Key::Command('b'), false, false);
    comes(&mut rt, file("doi.jpg", "image/jpeg"));
    assert_eq!(only(&rt).draft.text, "Our trip to Chiang Mai[image: doi.jpg] was lovely");
    let body = only(&rt).edit(Field::Body);
    assert_eq!(body.range(), (0, body.text.len()), "all of it is still selected");

    command(&mut rt, Key::Command('z'), false, false);
    assert_eq!(only(&rt).draft.text, "Our trip to Chiang Mai was lovely", "one step takes it back");
}

#[test]
fn a_picture_the_person_waits_for_leaves_the_caret_after_it() {
    let mut rt = saying("Here: ");
    drop_on(&mut rt, "composer-1-body", &["/tmp/cat.png"]);
    comes(&mut rt, file("cat.png", "image/png"));
    type_text(&mut rt, " and there");
    assert_eq!(only(&rt).draft.text, "Here: [image: cat.png] and there");
}

#[test]
fn a_picture_that_comes_while_the_assistant_writes_waits_until_it_is_done() {
    let mut rt = saying("our trip was lovely");
    drop_on(&mut rt, "composer-1-body", &["/Volumes/Far/doi.jpg"]);
    let id = rt.state.dock.composers()[0].id;
    let ask = AskId(1);
    rt.update(|host, _| {
        let writing = host.dock.writing_mut(id).unwrap();
        let before = writing.edit(Field::Body).text.clone();
        step(&mut writing.assist.phase, Event::Toggle);
        step(&mut writing.assist.phase, Event::Sent(Job { ask, kind: Kind::Write, target: 0..before.len(), before }));
    });
    comes(&mut rt, file("doi.jpg", "image/jpeg"));
    assert_eq!(only(&rt).draft.text, "our trip was lovely", "the words hold still for its answer");
    assert!(only(&rt).awaits_files(), "and the picture is still on its way");

    let answer = Ok("Our trip was wonderful.".to_owned());
    rt.update(|host, tx| assert!(assisted(host, ask, answer, tx.clock())));
    settle(&mut rt);
    assert_eq!(only(&rt).draft.text, "Our trip was wonderful.[image: doi.jpg]");
}

#[test]
fn the_host_reads_a_file_no_further_than_what_is_left_of_what_a_message_carries() {
    let mut rt = writing_new();
    drop_on(&mut rt, "composer-1-title-bar", &["/tmp/film-1.mov", "/tmp/film-2.mov"]);
    let (batch, _) = rt.state.file_reads[0];
    assert_eq!(rt.state.dock.takes(batch, 0), Some(OutgoingMessage::MOST_FILES));
    let film = OutgoingAttachment { data: vec![0; 1_000_000].into(), ..file("film-1.mov", "video/quicktime") };
    rt.update(|host, tx| attach(host, batch, 0, Ok(film), tx.clock()));
    settle(&mut rt);
    assert_eq!(rt.state.dock.takes(batch, 0), None, "it has come");
    assert_eq!(rt.state.dock.takes(batch, 1), Some(OutgoingMessage::MOST_FILES - 1_000_000));

    click(&mut rt, "composer-1-file-1-remove");
    assert_eq!(rt.state.dock.takes(batch, 1), None, "the person stopped it: what is behind it takes its turn");
}

#[test]
fn why_files_arent_attached_is_said_and_of_many_the_first_by_name() {
    let folder = |name: &str| Unattached::Folder(name.to_owned());
    assert_eq!(said(&[folder("Photos")]), "“Photos” is a folder. Compress it, then attach the .zip.");
    assert_eq!(
        said(&[folder("Photos"), folder("Report.pages")]),
        "“Photos” and “Report.pages” are folders. Compress them, then attach the .zip files."
    );
    let films: Vec<Unattached> = (1..=40).map(|n| Unattached::TooLarge(format!("{n}.mov"))).collect();
    assert_eq!(
        said(&films),
        "“1.mov”, “2.mov”, “3.mov”, “4.mov” and 36 more would take the message past 150 MB, the most any mail \
         service takes, so they aren’t attached."
    );
    assert_eq!(
        said(&films[..1]),
        "“1.mov” would take the message past 150 MB, the most any mail service takes, so it isn’t attached."
    );
}

#[test]
fn files_dropped_on_a_composer_attach_once_read() {
    let mut rt = writing_new();
    let (x, y) = rt.find("composer-1-panel").unwrap();
    rt.drop_files(vec![PathBuf::from("/tmp/plan.pdf")], Some((x, y)));
    settle(&mut rt);
    let [(batch, paths)] = rt.state.file_reads.as_slice() else { panic!("one batch") };
    let batch = *batch;
    assert_eq!(paths, &[PathBuf::from("/tmp/plan.pdf")]);
    assert!(texts(&rt).iter().any(|text| text == "plan.pdf"), "its name stands in for it");

    let file = OutgoingAttachment {
        name: "plan.pdf".to_owned(),
        mime_type: "application/pdf".to_owned(),
        data: Arc::from(&b"%PDF"[..]),
    };
    rt.update(|host, tx| attach(host, batch, 0, Ok(file), tx.clock()));
    settle(&mut rt);
    assert_eq!(only(&rt).draft.files.len(), 1);
    assert!(rt.find("composer-1-file-0").is_some());

    click(&mut rt, "composer-1-file-0-remove");
    assert!(only(&rt).draft.files.is_empty());
    assert!(rt.find("composer-1-files").is_none());
}

#[test]
fn a_file_that_cant_be_read_is_said() {
    let mut rt = writing_new();
    let (x, y) = rt.find("composer-1-panel").unwrap();
    rt.drop_files(vec![PathBuf::from("/tmp/locked.pdf")], Some((x, y)));
    settle(&mut rt);
    let batch = rt.state.file_reads[0].0;
    rt.update(|host, tx| attach(host, batch, 0, Err(Unattached::Unreadable("locked.pdf".to_owned())), tx.clock()));
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|text| text == "Couldn’t read “locked.pdf”, so it isn’t attached."));
    assert!(!only(&rt).awaits_files());
}

#[test]
fn files_left_out_for_either_reason_are_said_together() {
    let mut rt = writing_new();
    let (x, y) = rt.find("composer-1-panel").unwrap();
    let dropped = ["locked.pdf", "pipe", "film.mov", "backup.zip"].map(|name| PathBuf::from("/tmp").join(name));
    rt.drop_files(dropped.to_vec(), Some((x, y)));
    settle(&mut rt);
    let batch = rt.state.file_reads[0].0;
    let unattached = [
        Unattached::Unreadable("locked.pdf".to_owned()),
        Unattached::TooLarge("film.mov".to_owned()),
        Unattached::Unreadable("pipe".to_owned()),
        Unattached::TooLarge("backup.zip".to_owned()),
    ];
    for (index, unattached) in unattached.into_iter().enumerate() {
        rt.update(|host, tx| attach(host, batch, index, Err(unattached), tx.clock()));
        settle(&mut rt);
        assert_eq!(asked(&rt), index == 3, "said once the last has come, not one alert after another");
    }
    let said = "Couldn’t read “locked.pdf” and “pipe”, so they aren’t attached. “film.mov” and “backup.zip” would \
                take the message past 150 MB, the most any mail service takes, so they aren’t attached.";
    assert!(texts(&rt).iter().any(|text| text == said), "{:?}", texts(&rt));
    assert!(!only(&rt).awaits_files());
}

#[test]
fn a_file_slow_to_come_can_be_stopped_and_sending_waits_for_it_no_longer() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    let (x, y) = rt.find("composer-1-panel").unwrap();
    rt.drop_files(vec![PathBuf::from("/tmp/notes.txt"), PathBuf::from("/Volumes/Far/film.mov")], Some((x, y)));
    settle(&mut rt);
    let batch = rt.state.file_reads[0].0;
    let file = OutgoingAttachment {
        name: "notes.txt".to_owned(),
        mime_type: "text/plain".to_owned(),
        data: Arc::from(&b"step one"[..]),
    };
    rt.update(|host, tx| attach(host, batch, 0, Ok(file), tx.clock()));
    settle(&mut rt);
    assert_eq!(only(&rt).draft.files.len(), 1, "each comes as it is read");
    assert!(!can_send(&rt), "the other is still on its way");

    click(&mut rt, "composer-1-file-1-remove");
    assert!(can_send(&rt), "stopped, it holds sending up no longer");
    assert!(rt.find("composer-1-file-1").is_none());
    assert!(!asked(&rt), "the person stopped it: nothing to say");

    // Read at last, it is let go.
    let late = OutgoingAttachment {
        name: "film.mov".to_owned(),
        mime_type: "video/quicktime".to_owned(),
        ..only(&rt).draft.files[0].clone()
    };
    rt.update(|host, tx| attach(host, batch, 1, Ok(late), tx.clock()));
    settle(&mut rt);
    assert_eq!(only(&rt).draft.files.len(), 1);
}

#[test]
fn stopping_the_last_file_to_come_says_those_that_couldnt_be_attached() {
    let mut rt = writing_new();
    let (x, y) = rt.find("composer-1-panel").unwrap();
    rt.drop_files(vec![PathBuf::from("/tmp/locked.pdf"), PathBuf::from("/Volumes/Far/film.mov")], Some((x, y)));
    settle(&mut rt);
    let batch = rt.state.file_reads[0].0;
    rt.update(|host, tx| attach(host, batch, 0, Err(Unattached::Unreadable("locked.pdf".to_owned())), tx.clock()));
    settle(&mut rt);
    assert!(!asked(&rt), "one is still on its way");

    click(&mut rt, "composer-1-file-0-remove");
    assert!(texts(&rt).iter().any(|text| text == "Couldn’t read “locked.pdf”, so it isn’t attached."));
    assert!(!only(&rt).awaits_files());
}

#[test]
fn what_is_kept_meanwhile_names_the_files_on_their_way_until_each_came_or_wont() {
    let mut rt = saying("Here are the plans");
    let (x, y) = rt.find("composer-1-panel").unwrap();
    let dropped = ["/tmp/plans.pdf", "/tmp/locked.pdf", "/Volumes/Far/film.mov"];
    rt.drop_files(dropped.map(PathBuf::from).to_vec(), Some((x, y)));
    settle(&mut rt);
    let lacks = |rt: &mut Runtime<Host>| {
        let due = rt.state.dock.next_due().expect("to be kept anew");
        assert!(crate::poll(&mut rt.state, due));
        let store = &rt.state.store;
        let kept = store.draft(store.draft_message(&DraftId::new("D-1")).expect("in Drafts")).unwrap();
        kept.left_out.files.clone()
    };
    let named = |names: &[&str]| Missing::named(names.iter().map(|&name| name.to_owned()).collect());
    assert_eq!(lacks(&mut rt), named(&["plans.pdf", "locked.pdf", "film.mov"]));

    let batch = rt.state.file_reads[0].0;
    rt.update(|host, tx| attach(host, batch, 0, Ok(file("plans.pdf", "application/pdf")), tx.clock()));
    settle(&mut rt);
    assert_eq!(lacks(&mut rt), named(&["locked.pdf", "film.mov"]));
    click(&mut rt, "composer-1-file-2-remove");
    assert_eq!(lacks(&mut rt), named(&["locked.pdf"]), "the person stopped it");
    let locked = Unattached::Unreadable("locked.pdf".to_owned());
    rt.update(|host, tx| attach(host, batch, 1, Err(locked), tx.clock()));
    settle(&mut rt);
    assert_eq!(lacks(&mut rt), Missing::Nothing, "the person was told");
}

/// Closes the one composer with files on their way into it, opens its draft again, and has it go to Ploy.
fn closed_and_opened_again(rt: &mut Runtime<Host>) {
    rt.update(|host, _| crate::leaving::close(host, host.dock.composers()[0].id));
    settle(rt);
    click(rt, "composer-1-close-without-files-confirm");
    assert!(rt.state.dock.is_empty());
    rt.update(|host, _| {
        let kept = host.store.draft_message(&DraftId::new("D-1")).expect("in Drafts");
        assert!(crate::open(host, Request::Edit(kept)));
    });
    settle(rt);
    rt.update(|host, _| {
        let id = host.dock.composers()[0].id;
        host.dock.edit_mut(id, Field::To).unwrap().insert("ploy@ore.example");
        host.dock.writing_mut(id).unwrap().typed(Field::To, 0.0);
    });
}

/// Sends the message of the composer in front: whether it goes with nothing asked first.
fn goes(rt: &mut Runtime<Host>) -> bool {
    command(rt, Key::Enter, false, false);
    settle(rt);
    rt.state.sent.len() == 1
}

#[test]
fn a_file_still_missing_is_asked_about_though_one_of_its_name_was_there_before() {
    let mut rt = saying("Here is the plan");
    drop_on(&mut rt, "composer-1-title-bar", &["/tmp/plan.pdf"]);
    comes(&mut rt, file("plan.pdf", "application/pdf"));
    // Its newer version, still being read as the person closes.
    drop_on(&mut rt, "composer-1-title-bar", &["/Volumes/Far/plan.pdf"]);
    closed_and_opened_again(&mut rt);
    assert!(!goes(&mut rt) && says(&rt, "“plan.pdf” isn’t attached."));

    click(&mut rt, "composer-2-send-anyway-cancel");
    drop_on(&mut rt, "composer-2-title-bar", &["/Volumes/Far/plan.pdf"]);
    comes(&mut rt, file("plan.pdf", "application/pdf"));
    assert!(goes(&mut rt), "there it is");
}

#[test]
fn a_picture_put_back_among_the_words_is_missing_no_more() {
    let mut rt = saying("Our trip");
    drop_on(&mut rt, "composer-1-body", &["/Volumes/Far/doi.jpg"]);
    closed_and_opened_again(&mut rt);
    drop_on(&mut rt, "composer-2-body", &["/Volumes/Far/doi.jpg"]);
    comes(&mut rt, file("doi.jpg", "image/jpeg"));
    assert!(goes(&mut rt));
    assert_eq!(rt.state.sent[0].pictures.len(), 1);
}

#[test]
fn a_picture_pasted_with_words_that_never_came_is_asked_about() {
    let mut rt = saying("Here: ");
    let html = r#"<p>A <img src="https://ore.example/cat.png" alt="cat" width="120" height="80"> it is</p>"#;
    let paste = |rt: &mut Runtime<Host>| {
        rt.paste_content(ClipboardContent::new("A it is").with_html(html));
        settle(rt);
    };
    paste(&mut rt);
    closed_and_opened_again(&mut rt);
    assert!(!goes(&mut rt) && says(&rt, "“cat” isn’t attached."), "whoever gets it would see its name alone");

    click(&mut rt, "composer-2-send-anyway-cancel");
    let id = rt.state.dock.composers()[0].id;
    rt.update(|host, _| host.dock.writing_mut(id).unwrap().focus(Field::Body));
    settle(&mut rt);
    paste(&mut rt);
    let (batch, _) = *rt.state.fetches.last().expect("a picture being fetched");
    rt.update(|host, tx| attach(host, batch, 0, Ok(file("cat.png", "image/png")), tx.clock()));
    settle(&mut rt);
    assert!(goes(&mut rt), "pasted again, it came");
}
