use ore_core::{Answer, OutgoingAttachment};
use rune::Runtime;

use crate::start::Original;
use crate::tests::{
    Host, attached, click, command, drop_on, file, holding_keys, message, offering, only, press_space, rect, says,
    settle, type_text, window, writing_new,
};
use crate::writing::Field;
use crate::{Request, attach, open, read};

/// `count` files whose names are long, `size` bytes each.
fn files(count: usize, size: usize) -> Vec<OutgoingAttachment> {
    (1..=count)
        .map(|n| OutgoingAttachment {
            data: vec![0; size].into(),
            ..file(&format!("ใบแจ้งค่าบริการประจำเดือน {n}.pdf"), "application/pdf")
        })
        .collect()
}

/// Waits until nothing moves any more.
fn rest(rt: &mut Runtime<Host>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

/// What the line over the files says.
fn summary(rt: &Runtime<Host>) -> Option<String> {
    rt.find("composer-1-files-summary")?;
    let [_, top, _, tall] = rect(rt, "composer-1-files-summary");
    let within = |[_, y, _, _]: [f32; 4]| (top..top + tall).contains(&y);
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting && within(element.rect))
        .find_map(|element| element.text)
}

#[test]
fn many_files_leave_the_message_and_send_in_sight() {
    // As the window opens, and the room its top bar leaves in the smallest.
    for size in [(1200.0, 800.0), (720.0, 430.0)] {
        for count in [1, 2, 5, 12, 40] {
            let mut rt = writing_new();
            rt.set_viewport(size, 1.0);
            // With every bar it can show.
            rt.update(|host, _| host.assistant = offering(ore_ai::Offer::Ready));
            settle(&mut rt);
            click(&mut rt, "composer-1-assist");
            attached(&mut rt, files(count, 1));
            rest(&mut rt);
            let [_, top, _, tall] = rect(&rt, "composer-1-panel");
            let [_, send, _, send_tall] = rect(&rt, "composer-1-send");
            let [_, shelf, _, _] = rect(&rt, "composer-1-files");
            let [_, bar, _, bar_tall] = rect(&rt, "composer-1-title-bar");
            let says = format!("{count} files in {size:?}");
            assert!(shelf - bar - bar_tall >= 120.0, "{says}: {} points are left to write in", shelf - bar - bar_tall);
            assert!(send + send_tall <= top + tall, "{says}: Send stays in the composer");
        }
    }
}

#[test]
fn a_file_among_many_is_reached_by_scrolling_and_by_the_keys() {
    let mut rt = writing_new();
    attached(&mut rt, files(40, 1));
    let [_, top, _, tall] = rect(&rt, "composer-1-files-shown");
    let [_, last, _, _] = rect(&rt, "composer-1-file-39");
    assert!(last > top + tall, "the last is out of sight");
    rt.update(|_, tx| tx.focus("composer-1-file-38-remove", true));
    rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: rune::Mods::default() });
    rest(&mut rt);
    let [_, last, _, last_tall] = rect(&rt, "composer-1-file-39");
    assert!(last >= top && last + last_tall <= top + tall, "going to it brings it in sight");
}

#[test]
fn a_file_on_its_way_shows_at_once_after_those_there() {
    let mut rt = writing_new();
    attached(&mut rt, files(12, 1));
    drop_on(&mut rt, "composer-1-title-bar", &["/Volumes/Far/film.mov"]);
    rest(&mut rt);
    let [_, top, _, tall] = rect(&rt, "composer-1-files-shown");
    let [_, coming, _, coming_tall] = rect(&rt, "composer-1-file-12");
    assert!(coming >= top && coming + coming_tall <= top + tall, "scrolled into sight");
    assert!(says(&rt, "Attaching…"));
}

#[test]
fn several_files_are_counted_and_weighed() {
    let mut rt = writing_new();
    assert_eq!(summary(&rt), None);
    attached(&mut rt, files(1, 1_000_000));
    assert_eq!(summary(&rt), None, "the one there is says so itself");
    attached(&mut rt, files(2, 1_000_000));
    assert_eq!(summary(&rt).as_deref(), Some("3 files · 3 MB"));
    drop_on(&mut rt, "composer-1-title-bar", &["/Volumes/Far/film.mov"]);
    drop_on(&mut rt, "composer-1-body", &["/Volumes/Far/doi.jpg"]);
    assert_eq!(summary(&rt).as_deref(), Some("4 files · 3 MB"), "the one on its way with them, not the picture");
}

#[test]
fn what_is_past_what_the_account_takes_is_said_and_follows_from() {
    let mut rt = writing_new();
    attached(&mut rt, files(1, 22_000_000));
    assert_eq!(
        summary(&rt).as_deref(),
        Some("1 file · 22 MB, more than the 20 MB iCloud takes"),
        "of one as well, as its size alone doesn’t say it"
    );
    let work = rt.state.store.account(ore_core::fixture::WORK).unwrap().clone();
    rt.update(|host, tx| {
        let id = host.dock.composers()[0].id;
        host.dock.writing_mut(id).unwrap().send_from(&work, &work.address().email, tx.clock());
    });
    settle(&mut rt);
    assert_eq!(summary(&rt), None, "it goes from one that takes it");
}

/// A reply to the lunch message, written under it, made a forward.
fn made_a_forward() -> Runtime<Host> {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| host.reading = host.store.conversation(lunch).to_vec());
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Reply))));
    settle(&mut rt);
    let composer = rt.state.reads[0].0;
    rt.update(|host, _| read(host, composer, Original { text: Some("Lunch?".into()), ..Original::default() }));
    settle(&mut rt);
    click(&mut rt, "composer-1-kind");
    click(&mut rt, "composer-1-answer-forward");
    type_text(&mut rt, "nok@ore.example, ");
    rt
}

#[test]
fn a_forward_waiting_for_its_messages_files_says_so_until_they_come() {
    let mut rt = made_a_forward();
    assert!(says(&rt, "Original message’s files"), "why Send waits");
    assert!(!rt.state.dock.can_send(only_id(&rt)));
    let composer = only_id(&rt);
    let original = Original { files: vec![file("menu.pdf", "application/pdf")], ..Original::default() };
    rt.update(|host, _| read(host, composer, original));
    settle(&mut rt);
    assert!(!says(&rt, "Original message’s files"));
    assert!(says(&rt, "menu.pdf"));
}

#[test]
fn a_forward_goes_without_its_messages_files_when_the_person_wont_wait() {
    let mut rt = made_a_forward();
    click(&mut rt, "composer-1-file-0-remove");
    assert!(!says(&rt, "Original message’s files"));
    assert!(rt.state.dock.can_send(only_id(&rt)));
    let composer = only_id(&rt);
    let original = Original { files: vec![file("menu.pdf", "application/pdf")], ..Original::default() };
    rt.update(|host, _| read(host, composer, original));
    settle(&mut rt);
    assert!(only(&rt).draft.files.is_empty(), "what comes after all isn’t carried");
}

fn only_id(rt: &Runtime<Host>) -> crate::dock::ComposerId {
    rt.state.dock.composers()[0].id
}

#[test]
fn files_taken_off_one_after_another_with_the_keys_hand_the_keys_on() {
    let mut rt = writing_new();
    attached(&mut rt, files(3, 1));
    rt.update(|_, tx| tx.focus("composer-1-file-1-remove", true));
    settle(&mut rt);
    press_space(&mut rt);
    assert_eq!(only(&rt).draft.files.len(), 2);
    assert_eq!(holding_keys(&mut rt).as_deref(), Some("composer-1-file-1-remove"), "that of the next file");
    press_space(&mut rt);
    assert_eq!(holding_keys(&mut rt).as_deref(), Some("composer-1-file-0-remove"), "that of the one before the last");
    press_space(&mut rt);
    assert!(only(&rt).draft.files.is_empty());
    assert_eq!(crate::tests::focused(only(&rt)), Some(Field::To), "back where they were writing");
    command(&mut rt, rune::Key::Command('z'), false, false);
    assert_eq!(only(&rt).draft.files.len(), 1, "from where ⌘Z gives them back");
}

#[test]
fn a_file_comes_in_the_tile_it_was_on_its_way_in_and_leaves_the_keys_where_they_are() {
    let mut rt = writing_new();
    drop_on(&mut rt, "composer-1-title-bar", &["/tmp/plan.pdf", "/Volumes/Far/film.mov"]);
    let (batch, _) = rt.state.file_reads[0];
    rt.update(|_, tx| tx.focus("composer-1-file-0-remove", true));
    settle(&mut rt);
    rt.update(|host, tx| attach(host, batch, 0, Ok(file("plan.pdf", "application/pdf")), tx.clock()));
    settle(&mut rt);
    assert_eq!(only(&rt).draft.files.len(), 1);
    assert_eq!(holding_keys(&mut rt).as_deref(), Some("composer-1-file-0-remove"));

    rt.update(|_, tx| tx.focus("composer-1-file-1-remove", true));
    settle(&mut rt);
    press_space(&mut rt);
    assert!(only(&rt).coming.is_empty(), "the other is waited for no longer");
    assert_eq!(holding_keys(&mut rt).as_deref(), Some("composer-1-file-0-remove"), "the one before it");
}
