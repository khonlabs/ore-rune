use ore_core::{Document, Scope, fixture};
use rune::Runtime;

use super::*;
use crate::tests::{Host, offering, reading_sized, settle, type_key};

/// Opens the toolbar's More and picks its item keyed `key`.
pub(crate) fn pick_from_more(rt: &mut Runtime<Host>, key: &str) {
    assert!(rt.find("reader-more").is_some(), "the toolbar has More");
    rt.click("reader-more");
    settle(rt);
    assert!(rt.find(key).is_some(), "More holds {key}");
    rt.click(key);
    settle(rt);
}

/// How wide each button stands in these tests: a regular icon button.
const TOOL: f32 = 24.0;

/// Everything offered for one open conversation of kept mail, with an assistant.
fn open_conversation() -> Offered {
    Offered {
        filing: 3,
        move_to: true,
        label_as: true,
        snooze: true,
        view: true,
        summarize: true,
        translate: true,
        more: true,
    }
}

#[test]
fn nothing_folds_while_everything_fits() {
    let offered = open_conversation();
    let room = offered.width(&[], TOOL);
    assert_eq!(folding(&offered, TOOL, room, None), Vec::<Tool>::new());
    assert_eq!(folding(&offered, TOOL, room + 100.0, None), Vec::<Tool>::new());
}

#[test]
fn tools_fold_in_order_as_the_room_shrinks() {
    let offered = open_conversation();
    let mut folded = Vec::new();
    for (at, &tool) in Tool::FOLDING.iter().enumerate() {
        folded.push(tool);
        let room = offered.width(&folded, TOOL);
        assert_eq!(folding(&offered, TOOL, room, None), Tool::FOLDING[..=at], "fitting {room} points");
    }
}

#[test]
fn a_tool_not_offered_never_folds() {
    let offered = Offered { summarize: false, translate: false, ..open_conversation() };
    let folded = folding(&offered, TOOL, offered.width(&[Tool::View, Tool::LabelAs], TOOL), None);
    assert_eq!(folded, vec![Tool::View, Tool::LabelAs]);
}

#[test]
fn the_tool_whose_menu_is_open_stays() {
    let offered = open_conversation();
    let room = offered.width(&[Tool::View, Tool::Translate, Tool::Summarize, Tool::MoveTo], TOOL);
    let folded = folding(&offered, TOOL, room, Some(Tool::LabelAs));
    assert!(!folded.contains(&Tool::LabelAs));
    assert!(folded.contains(&Tool::MoveTo));
}

#[test]
fn folding_into_more_brings_more_along_for_several_messages() {
    // Several messages, nothing of More's own: More shows only once something folds into it.
    let offered = Offered { filing: 3, move_to: true, label_as: true, snooze: true, ..Offered::default() };
    let whole = offered.width(&[], TOOL);
    let folded = offered.width(&[Tool::LabelAs], TOOL);
    // Label as… leaves its cluster, and More comes in a cluster of its own past the ends' room.
    assert!(folded > whole - TOOL, "More costs more than the button it takes: {folded} against {whole}");
    assert_eq!(folding(&offered, TOOL, whole, None), Vec::<Tool>::new());
    assert_eq!(folding(&offered, TOOL, whole - 1.0, None), vec![Tool::LabelAs, Tool::MoveTo]);
}

#[test]
fn filing_marking_and_more_fit_the_narrowest_reader() {
    // A reader at its narrowest (360 points) beside other panes keeps about 268 for its toolbar.
    let offered = open_conversation();
    let everything = Tool::FOLDING;
    assert!(offered.width(&everything, TOOL) <= 268.0, "{}", offered.width(&everything, TOOL));
}

#[test]
fn widths_add_up_cluster_by_cluster() {
    let offered = Offered { filing: 2, ..Offered::default() };
    // Filing (2) and marking (2), each on a cluster, a gap apart.
    assert_eq!(offered.width(&[], TOOL), 2.0 * cluster(2, TOOL) + space::SM);
    assert_eq!(cluster(1, TOOL), TOOL + 2.0 * space::XS + 2.0 * LINE);
}

/// The design conversation open, its newest message, with an assistant, in a window `width`
/// points wide: the toolbar has all of that width.
fn design_at(width: f32) -> (Runtime<Host>, MessageId) {
    let store = fixture::demo();
    let open = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    let mut rt = reading_sized(store, Scope::Mailbox(fixture::WORK_INBOX), open, Document::default(), (width, 700.0));
    rt.state.assistant = offering(Offer::Ready);
    rt.invalidate();
    settle(&mut rt);
    (rt, open)
}

/// Where the element keyed `key` is drawn, while it is.
fn rect(rt: &Runtime<Host>, key: &str) -> Option<[f32; 4]> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect)
}

#[test]
fn a_wide_toolbar_holds_every_tool_on_one_line() {
    let (rt, _) = design_at(900.0);
    let keys =
        ["reader-archive", "reader-move", "reader-read", "reader-snooze", "reader-view-thread", "reader-summarize"];
    let middle = |[_, y, _, h]: [f32; 4]| y + h / 2.0;
    let line = middle(rect(&rt, "reader-more").expect("More shows"));
    for key in keys {
        let at = rect(&rt, key).unwrap_or_else(|| panic!("{key} shows"));
        assert!((middle(at) - line).abs() < 1.0, "{key} at {at:?} on the toolbar's line");
    }
    // What files and marks leads; how the conversation reads ends it.
    assert!(rect(&rt, "reader-snooze").unwrap()[0] < rect(&rt, "reader-view-thread").unwrap()[0]);
    assert!(rect(&rt, "reader-summarize").unwrap()[0] < rect(&rt, "reader-more").unwrap()[0]);
}

#[test]
fn the_header_holds_no_tools() {
    let (rt, _) = design_at(900.0);
    let header = rect(&rt, "reader-header").expect("the header shows");
    for key in ["reader-view-thread", "reader-summarize", "reader-more"] {
        let [_, y, _, _] = rect(&rt, key).unwrap();
        assert!(y < header[1], "{key} is on the toolbar, above the header");
    }
}

#[test]
fn a_narrow_toolbar_folds_into_more_and_keeps_within_its_room() {
    for width in [240.0, 300.0, 360.0] {
        let (rt, _) = design_at(width);
        let toolbar = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(ACTIONS)).expect("the toolbar");
        let within = rt.elements().into_iter().filter(|e| e.path.starts_with(&format!("{}/", toolbar.path)));
        for e in within.filter(|e| e.rect[2] > 0.0) {
            let what = e.key.clone().unwrap_or_else(|| e.path.clone());
            assert!(e.rect[0] + e.rect[2] <= width + 0.5, "{width}: {what} at {:?} past the toolbar", e.rect);
        }
        assert!(rect(&rt, "reader-view-thread").is_none(), "{width}: the switch folded first");
        assert!(rect(&rt, "reader-archive").is_some() && rect(&rt, "reader-flag").is_some(), "{width}: never folded");
    }
}

#[test]
fn more_holds_what_folded_into_it() {
    let (mut rt, _) = design_at(300.0);
    assert!(rect(&rt, "reader-view-thread").is_none());
    pick_from_more(&mut rt, "reader-more-view-chat");
    assert_eq!(rt.state.conversation_view, ConversationView::Chat);
    assert!(!rt.state.reader.is_asking(), "the menu closed");
}

#[test]
fn the_key_for_a_folded_menu_brings_its_button_back_to_open_under() {
    let width = 240.0;
    let (mut rt, _) = design_at(width);
    assert!(rect(&rt, "reader-move").is_none(), "Move to… folded");
    assert!(type_key(&mut rt, 'v'));
    assert!(matches!(rt.state.reader.asking, Some(Asking::MoveTo(_))));
    let [x, _, w, _] = rect(&rt, "reader-move").expect("its button came back");
    assert!(x + w <= width + 0.5, "within the toolbar");
    let targets = rt.elements().into_iter().filter(|e| e.key.as_ref().is_some_and(|k| k.starts_with("move-to-")));
    assert!(targets.count() > 0, "its mailboxes show");

    rt.update(|host, _| host.reader.stop_asking());
    settle(&mut rt);
    assert!(rect(&rt, "reader-move").is_none(), "folded again once its menu closed");
}

#[test]
fn the_key_for_a_menu_on_the_toolbar_opens_it_there() {
    let (mut rt, _) = design_at(900.0);
    assert!(type_key(&mut rt, 'v'));
    assert!(matches!(rt.state.reader.asking, Some(Asking::MoveTo(_))));
    assert!(!menu::toolbar_open(&rt.state));
}

#[test]
fn more_mutes_and_handles_the_whole_conversation() {
    let (mut rt, open) = design_at(900.0);
    rt.click("reader-more");
    settle(&mut rt);
    for key in ["reader-menu-mute", "reader-expand-all", "reader-copy-markdown", "reader-print"] {
        assert!(rt.find(key).is_some(), "More holds {key}");
    }
    rt.click("reader-menu-mute");
    settle(&mut rt);
    assert!(rt.state.store.is_muted(open));
}
