use std::time::Duration;

use ore_core::density::Density;
use ore_core::{Message, MessageId, Scope, fixture};
use ore_ui::{face, format};
use rune::Runtime;

use crate::tests::{Host, rect, texts, window};
use crate::{row, row_height, rows};

/// All Inboxes in a window, its rows showing as much of their messages as `density` says.
fn listed(density: Density) -> Runtime<Host> {
    let mut rt = window(Scope::AllInboxes);
    show(&mut rt, density);
    rt
}

/// Has the list show its rows as `density` says, and lets it settle.
fn show(rt: &mut Runtime<Host>, density: Density) {
    rt.update(|host, _| host.density = density);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// The first rows on screen whose messages have something to preview.
fn previewed(rt: &Runtime<Host>) -> Vec<(MessageId, String)> {
    let store = &rt.state.store;
    let ids = rows(&rt.state);
    let shown = ids.iter().take(3).filter_map(|&id| store.message(id).map(|message| (id, message.preview.clone())));
    shown.filter(|(_, preview)| !preview.is_empty()).collect()
}

#[test]
fn a_full_row_is_three_lines_tall_and_previews_what_its_message_says() {
    let rt = listed(Density::Full);
    let ids = rows(&rt.state);
    let [first, second] = [ids[0], ids[1]].map(|id| rect(&rt, &row::key(id)));
    assert_eq!(first[3], row_height(Density::Full));
    assert_eq!(second[1] - first[1], row_height(Density::Full), "one row under the next");
    assert_eq!(rect(&rt, &format!("message-{}-check", ids[0].0))[2], face::SIZE);
    let previews = previewed(&rt);
    assert!(!previews.is_empty(), "the demo's first rows preview something");
    let shown = texts(&rt);
    for (id, preview) in previews {
        assert!(shown.contains(&preview), "{id:?} previews {preview:?}");
    }
}

#[test]
fn a_compact_row_is_one_line_tall_with_a_small_face_its_subject_then_its_preview() {
    let rt = listed(Density::Compact);
    let ids = rows(&rt.state);
    let [first, second] = [ids[0], ids[1]].map(|id| rect(&rt, &row::key(id)));
    assert_eq!(first[3], row_height(Density::Compact));
    assert_eq!(second[1] - first[1], row_height(Density::Compact), "one row under the next");
    assert_eq!(rect(&rt, &format!("message-{}-check", ids[0].0))[2], face::SMALL);
    let shown = texts(&rt);
    let store = &rt.state.store;
    for &id in ids.iter().take(3) {
        let message = store.message(id).unwrap();
        assert!(shown.contains(&message.display_subject().to_owned()), "{id:?} says its subject");
    }
    let previews = previewed(&rt);
    assert!(!previews.is_empty(), "the demo's first rows preview something");
    for (id, preview) in previews {
        assert!(shown.contains(&preview), "{id:?} previews {preview:?}");
        let subject = store.message(id).unwrap().display_subject().to_owned();
        let [subject, preview] = [subject, preview].map(|said| {
            let drawn = rt.elements().into_iter().find(|element| element.text.as_deref() == Some(said.as_str()));
            drawn.unwrap_or_else(|| panic!("{said:?} is drawn")).rect
        });
        assert!(preview[0] > subject[0], "{id:?}'s preview after its subject, on its line");
        assert_eq!(preview[1] + preview[3] / 2.0, subject[1] + subject[3] / 2.0, "on one line");
    }
}

#[test]
fn a_row_shows_its_flag_and_importance_only_while_it_has_them() {
    let rt = listed(Density::Compact);
    let store = &rt.state.store;
    let on_screen: Vec<MessageId> =
        rows(&rt.state).iter().copied().filter(|id| crate::tests::has(&rt, &row::key(*id))).collect();
    let flagged = |id: &MessageId| store.message(*id).is_some_and(|message| message.is_flagged());
    assert!(on_screen.iter().any(flagged) && !on_screen.iter().all(flagged), "rows of both kinds on screen");
    for id in on_screen {
        let message = store.message(id).unwrap();
        let flagged = crate::tests::has(&rt, &format!("message-{}-flagged", id.0));
        assert_eq!(flagged, message.is_flagged(), "{id:?} flagged as it is");
        let important = crate::tests::has(&rt, &format!("message-{}-marked-important", id.0));
        assert_eq!(important, store.importance(message) == Some(true), "{id:?} important as it is");
    }
}

#[test]
fn a_rows_name_says_that_its_message_carries_files() {
    let rt = listed(Density::Full);
    let named = |id: MessageId| {
        let row = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(&row::key(id)));
        row.and_then(|row| row.label)
    };
    let store = &rt.state.store;
    let mut seen = [false; 2];
    for (id, name) in rows(&rt.state).iter().filter_map(|&id| Some((id, named(id)?))) {
        let files = store.message(id).is_some_and(Message::has_files);
        assert_eq!(name.contains(", has attachments"), files, "{name:?}");
        seen[usize::from(files)] = true;
    }
    assert_eq!(seen, [true; 2], "rows of both kinds are on screen");
}

#[test]
fn a_row_shows_a_clock_that_says_when_what_waits_in_it_goes() {
    let mut rt = window(Scope::Mailbox(fixture::WORK_INBOX));
    let id = rows(&rt.state)[0];
    let clock = format!("message-{}-scheduled", id.0);
    rt.update(|host, _| host.conversations = true);
    rt.settle_all();
    assert!(!crate::tests::has(&rt, &clock), "nothing waits in it");

    let at = format::now() + Duration::from_secs(24 * 3600);
    rt.update(|host, _| {
        let answer = fixture::scheduled(host.store.message(id).unwrap(), at);
        host.store.ingest(answer).unwrap();
    });
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let shown = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(clock.as_str()));
    let said = format!("Scheduled for {}", format::coming(at, format::now()));
    assert_eq!(shown.expect("a clock").label.as_deref(), Some(said.as_str()));
    let row = rt.elements().into_iter().find(|element| element.key == Some(row::key(id))).unwrap();
    assert!(row.label.is_some_and(|name| name.contains(", scheduled")), "its name says so");
}

#[test]
fn a_compact_rows_buttons_sit_inside_its_one_line() {
    let rt = listed(Density::Compact);
    let id = rows(&rt.state)[0];
    let [_, row_top, _, row_h] = rect(&rt, &row::key(id));
    let [_, top, _, h] = rect(&rt, &format!("message-{}-actions", id.0));
    assert!(top >= row_top && top + h <= row_top + row_h, "the cluster inside the row: {top}+{h} in {row_top}+{row_h}");
    assert_eq!(top - row_top, row_top + row_h - (top + h), "centred on the line");
}

#[test]
fn another_density_takes_the_rows_on_screen_to_its_height_at_once() {
    let mut rt = listed(Density::Full);
    let ids = rows(&rt.state);
    let full_on_screen = ids.iter().filter(|id| crate::tests::has(&rt, &row::key(**id))).count();

    show(&mut rt, Density::Compact);
    let tops: Vec<f32> = ids.iter().take(4).map(|id| rect(&rt, &row::key(*id))[1]).collect();
    let steps: Vec<f32> = tops.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert_eq!(steps, [row_height(Density::Compact); 3], "each row a line under the one before");
    let compact_on_screen = ids.iter().filter(|id| crate::tests::has(&rt, &row::key(**id))).count();
    assert!(compact_on_screen >= full_on_screen, "as many rows or more: {compact_on_screen} of {full_on_screen}");

    show(&mut rt, Density::Full);
    assert_eq!(rect(&rt, &row::key(ids[0]))[3], row_height(Density::Full), "and back");
}

#[test]
fn compact_rows_line_their_senders_up_whether_or_not_their_account_marks_importance() {
    let rt = listed(Density::Compact);
    let store = &rt.state.store;
    let on_screen: Vec<MessageId> =
        rows(&rt.state).iter().copied().filter(|id| crate::tests::has(&rt, &row::key(*id))).collect();
    let marked = |id: &MessageId| store.message(*id).and_then(|message| store.importance(message)).is_some();
    assert!(on_screen.iter().any(marked) && !on_screen.iter().all(marked), "rows of both kinds on screen");
    let lefts: Vec<f32> = on_screen.iter().map(|id| rect(&rt, &format!("message-{}-sender", id.0))[0]).collect();
    assert!(lefts.windows(2).all(|pair| pair[0] == pair[1]), "one column: {lefts:?}");
}
