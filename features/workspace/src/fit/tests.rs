use ore_core::Selection;
use ore_ui::panes::GAP;

use super::*;
use crate::{Shows, Workspace};

/// A tab with a message open beside the list.
fn reading() -> Workspace {
    let mut workspace = Workspace::default();
    workspace.open(Shows::Page);
    workspace
}

fn shown(workspace: &Workspace, width: f32) -> Vec<Shows> {
    let tab = workspace.tab();
    let fit = Fit::of(tab, width, GAP);
    assert_eq!(fit.shown.len() + fit.away.len(), tab.panes().count(), "every pane is somewhere");
    fit.shown.iter().filter_map(|&id| tab.pane(id)).map(|pane| pane.shows).collect()
}

#[test]
fn all_show_in_the_order_they_lie_while_there_is_room() {
    let mut workspace = reading();
    workspace.open(Shows::Chat);

    let wants = Fit::wants(workspace.tab(), GAP);
    assert_eq!(shown(&workspace, wants), [Shows::List, Shows::Page, Shows::Chat]);
    assert_eq!(shown(&workspace, wants - 1.0), [Shows::Page, Shows::Chat], "the list was used longest ago");
}

#[test]
fn the_pane_used_last_shows_however_narrow_the_window() {
    let mut workspace = reading();
    let list = workspace.tab().pane_showing(Shows::List).expect("it opens with a list");
    assert_eq!(shown(&workspace, 100.0), [Shows::Page]);

    workspace.use_pane(list);
    assert_eq!(shown(&workspace, 100.0), [Shows::List]);
}

#[test]
fn a_minimized_pane_takes_no_room() {
    let mut workspace = reading();
    let chat = workspace.open(Shows::Chat);
    workspace.minimize(chat);

    let room = Shows::List.least() + GAP + Shows::Page.least();
    assert_eq!(shown(&workspace, room), [Shows::List, Shows::Page]);
    assert_eq!(Fit::of(workspace.tab(), room, GAP).away, [chat]);
}

#[test]
fn the_page_keeps_its_room_beside_the_list_while_no_message_is_open() {
    let mut workspace = reading();
    let wants = Fit::wants(workspace.tab(), GAP);
    workspace.follow(&Selection::None);
    assert_eq!(shown(&workspace, wants), [Shows::List]);
    let fit = Fit::of(workspace.tab(), wants, GAP);
    assert_eq!(fit.away, [], "it waits nowhere");
    assert!(!fit.alone, "the list stands as it does beside a message");
    assert_eq!(Fit::wants(workspace.tab(), GAP), wants, "so nothing round the panes moves as one opens");

    workspace.open(Shows::Calendar);
    workspace.close(Shows::List);
    assert_eq!(Fit::wants(workspace.tab(), GAP), Shows::Calendar.least(), "nor any without the list");
    assert!(Fit::of(workspace.tab(), wants, GAP).alone, "the calendar is a page of its own");
}
