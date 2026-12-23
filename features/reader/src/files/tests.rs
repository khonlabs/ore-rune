use ore_core::chat::ConversationView;
use ore_core::{Attachments, ServerError};
use rune::Runtime;

use super::*;
use crate::tests::{Host, carrying, rect, settle, tab_to, texts};

const WIDE: (f32, f32) = (900.0, 700.0);

fn pdf(name: &str) -> Attachment {
    file(2, name)
}

/// The file at `part`, a megabyte of it.
fn file(part: usize, name: &str) -> Attachment {
    Attachment {
        part: part.to_string(),
        name: name.to_owned(),
        mime_type: "application/pdf".to_owned(),
        size: 1_000_000,
        ..Attachment::default()
    }
}

fn files(count: usize) -> Vec<Attachment> {
    (0..count).map(|n| file(n + 2, &format!("page-{}.pdf", n + 1))).collect()
}

/// The names of the files that show, in turn.
fn named(rt: &Runtime<Host>) -> Vec<String> {
    texts(rt).into_iter().filter(|text| text.starts_with("page-")).collect()
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    rt.click(key);
    settle(rt);
}

fn label(rt: &Runtime<Host>, key: &str) -> String {
    let shown = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key));
    shown.and_then(|element| element.label).unwrap_or_else(|| panic!("{key} says nothing"))
}

#[test]
fn a_file_shows_its_name_and_size_opens_when_pressed_and_saves_by_its_button() {
    let (mut rt, message) = carrying(vec![pdf("notes.pdf")], WIDE);
    let (tile, part) = (file_key(message, "2"), "2".to_owned());
    assert_eq!(label(&rt, &tile), "Open notes.pdf, 1 MB");
    let shown = texts(&rt);
    for said in ["notes.pdf", "1 MB", "PDF"] {
        assert!(shown.iter().any(|text| text == said), "{said} in {shown:?}");
    }

    click(&mut rt, &tile);
    assert_eq!(rt.state.opened_files, [(message, part.clone())]);
    assert!(rt.state.saved_files.is_empty());
    assert!(!rt.state.reader.is_asking());

    click(&mut rt, &format!("{tile}-save"));
    assert_eq!(rt.state.saved_files, [(message, part)]);
    assert_eq!(rt.state.opened_files.len(), 1, "saving opens nothing");
}

#[test]
fn the_keys_reach_a_file_and_open_it_or_save_it() {
    for view in [ConversationView::Thread, ConversationView::Chat] {
        let (mut rt, message) = carrying(vec![pdf("notes.pdf")], WIDE);
        rt.update(|host, _| host.conversation_view = view);
        settle(&mut rt);
        let (tile, part) = (file_key(message, "2"), "2".to_owned());
        let press = |rt: &mut Runtime<Host>, on: &str, key: rune::Key| {
            tab_to(rt, on);
            rt.key(rune::KeyEvent { key, mods: rune::Mods::default() });
            settle(rt);
        };
        press(&mut rt, &tile, rune::Key::Text(" ".to_owned()));
        press(&mut rt, &tile, rune::Key::Enter);
        let opened = (message, part.clone());
        assert_eq!(rt.state.opened_files, [opened.clone(), opened], "Space and Return, read as {view:?}");
        press(&mut rt, &format!("{tile}-save"), rune::Key::Text(" ".to_owned()));
        assert_eq!(rt.state.saved_files, [(message, part)]);
    }
}

#[test]
fn a_file_says_what_is_under_way_with_it_once_that_takes_a_while() {
    let (mut rt, message) = carrying(vec![pdf("notes.pdf")], WIDE);
    let tile = file_key(message, "2");
    let says = |rt: &Runtime<Host>, said: &str| texts(rt).iter().any(|text| text == said);
    for (state, doing) in [(FileState::Opening, "Opening"), (FileState::Saving, "Saving")] {
        rt.update(|host, _| {
            host.files.insert((message, "2".to_owned()), state);
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(label(&rt, &tile), format!("{doing} notes.pdf"));
        rt.frame(1.0);
        settle(&mut rt);
        assert!(says(&rt, &format!("{doing}…")), "{:?}", texts(&rt));
        assert!(rt.find(&format!("{tile}-save")).is_some(), "the button stays, a spinner on it");

        rt.update(|host, _| host.files.clear());
        settle(&mut rt);
        assert_eq!(label(&rt, &tile), "Open notes.pdf, 1 MB");
        assert!(!says(&rt, &format!("{doing}…")));
    }
}

#[test]
fn a_long_name_leaves_a_file_its_size_its_extension_and_its_save_button() {
    let long = [
        "Quarterly_report_2026_final_v3_signed.pdf",
        "รายงานผลการดำเนินงานและงบการเงินรวมประจำไตรมาสที่ 3 ปี 2569 ฉบับแก้ไขครั้งที่ 2.pdf",
    ];
    for (name, size) in long.into_iter().flat_map(|name| [WIDE, (344.0, 700.0)].map(|size| (name, size))) {
        for view in [ConversationView::Thread, ConversationView::Chat] {
            let (mut rt, message) = carrying(vec![pdf(name)], size);
            for percent in [100, 200] {
                rt.update(|host, _| {
                    host.conversation_view = view;
                    host.text_scale = TextScale::nearest(percent);
                });
                settle(&mut rt);
                let at = format!("{name} in {} read as {view:?} at {percent} %", size.0);
                let end = |[x, _, w, _]: [f32; 4]| x + w;
                let tile = file_key(message, "2");
                let (all, opens) = (rect(&rt, &format!("reader-files-{}", message.0)), rect(&rt, &tile));
                let save = rect(&rt, &format!("{tile}-save"));
                assert!(end(opens) <= end(all) + 0.5, "{at}: the tile ends at {}, its row at {}", end(opens), end(all));
                assert!(end(save) <= end(opens), "{at}: Save ends at {}, its tile at {}", end(save), end(opens));
                let shown = |said: &str| {
                    let shown = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(said));
                    shown.unwrap_or_else(|| panic!("{at}: {said} isn’t shown")).rect
                };
                let named = rt.state.store.attachment(message, "2").unwrap().file_name(Platform::current());
                assert!(end(shown("1 MB")) <= save[0], "{at}: the size stands clear of Save");
                assert!(end(shown(&named)) <= save[0], "{at}: the name stands clear of Save");
            }
        }
    }
}

#[test]
fn files_are_counted_weighed_and_saved_together_where_there_are_several() {
    let (mut rt, message) = carrying(files(3), WIDE);
    assert!(texts(&rt).iter().any(|text| text == "3 files · 3 MB"), "{:?}", texts(&rt));
    click(&mut rt, &format!("reader-files-{}-save", message.0));
    assert_eq!(rt.state.saved_all, [message]);
    assert!(rt.state.saved_files.is_empty());

    let (rt, message) = carrying(files(1), WIDE);
    assert!(rt.find(&format!("reader-files-{}-save", message.0)).is_none(), "one is saved by its own button");
}

#[test]
fn many_files_show_their_first_until_the_person_asks_for_the_rest() {
    let first = |count: usize| (1..=count).map(|n| format!("page-{n}.pdf")).collect::<Vec<_>>();
    for (view, most, some) in [(ConversationView::Thread, 12, 8), (ConversationView::Chat, 6, 4)] {
        let shown = |count: usize| {
            let (mut rt, message) = carrying(files(count), (900.0, 2000.0));
            rt.update(|host, _| host.conversation_view = view);
            settle(&mut rt);
            (rt, format!("reader-files-{}-more", message.0))
        };
        let (rt, more) = shown(most);
        assert_eq!(named(&rt), first(most), "read as {view:?}");
        assert!(rt.find(&more).is_none());

        let (mut rt, more) = shown(most + 1);
        assert_eq!(named(&rt), first(some));
        assert_eq!(label(&rt, &more), format!("Show {} More", most + 1 - some));
        assert!(texts(&rt).iter().any(|text| text.starts_with(&format!("{} files", most + 1))), "all are counted");
        click(&mut rt, &more);
        assert_eq!(named(&rt), first(most + 1));
        assert_eq!(label(&rt, &more), "Show Fewer");
        click(&mut rt, &more);
        assert_eq!(named(&rt), first(some));
    }
}

#[test]
fn a_message_whose_files_arent_listed_yet_says_it_has_some_and_how_far_they_have_come() {
    let says = |rt: &Runtime<Host>, message: MessageId| {
        rt.find(&format!("reader-files-{}-unlisted", message.0)).is_some() && texts(rt).iter().any(|t| t == "Files")
    };
    for view in [ConversationView::Thread, ConversationView::Chat] {
        let (mut rt, message) = carrying(Attachments::Unlisted { files: true }, WIDE);
        rt.update(|host, _| host.conversation_view = view);
        settle(&mut rt);
        assert!(says(&rt, message) && texts(&rt).iter().any(|text| text == "Not downloaded yet"), "{:?}", texts(&rt));
        rt.update(|host, _| host.bodies.clear());
        settle(&mut rt);
        assert!(says(&rt, message) && texts(&rt).iter().any(|text| text == "Coming with the message"));
        rt.update(|host, _| {
            host.failed.insert(message, ServerError::Unavailable("No connection.".to_owned()));
        });
        settle(&mut rt);
        assert!(says(&rt, message) && texts(&rt).iter().any(|text| text == "Not downloaded"));
    }
    let (rt, message) = carrying(Attachments::Unlisted { files: false }, WIDE);
    assert!(!says(&rt, message), "nor does one without");
}
