use ore_feature_workspace::{PaneId, Tab};

use super::*;

/// What lies in each tab, with whether it is put away.
fn laid(workspace: &Workspace) -> Vec<Vec<(Shows, Stand)>> {
    let panes = |tab: &Tab| tab.panes().iter().map(|pane| (pane.shows, pane.stand)).collect();
    workspace.tabs().iter().map(panes).collect()
}

fn pane(workspace: &Workspace, shows: Shows) -> PaneId {
    workspace.tab().pane_showing(shows).expect("a pane shows it")
}

#[test]
fn the_tabs_come_back_as_they_were_left() {
    let flagged = Place { scope: Scope::Flagged, ..Place::default() };
    let reading =
        Place { scope: Scope::Mailbox(MailboxId(7)), selection: Selection::One(MessageId(42)), ..Place::default() };
    let mut workspace = Workspace::default();
    workspace.open(Shows::Chat);
    workspace.minimize(pane(&workspace, Shows::List));
    workspace.open_tab(&[Shows::Note(NoteId(3)), Shows::Page], Place::default(), flagged.clone());

    let restored = KeptWorkspace::of(&workspace, &reading).restored();

    assert_eq!(laid(&restored), laid(&workspace));
    assert_eq!(restored.shown_at(), 1);
    assert_eq!(restored.tab().left(), &reading, "where the person is in the tab that shows");
    assert_eq!(restored.tabs()[0].left(), &flagged, "and where they left the other");
}

#[test]
fn a_message_being_written_isnt_kept_as_a_pane() {
    let mut workspace = Workspace::default();
    workspace.open(Shows::Draft(1));
    let restored = KeptWorkspace::of(&workspace, &Place::default()).restored();
    assert_eq!(restored.tab().pane_showing(Shows::Draft(1)), None);
    assert_eq!(restored.tab().panes().len(), 2);
}

#[test]
fn every_scope_and_pane_reads_back_by_its_name() {
    for scope in SCOPES.iter().map(|&(_, scope)| scope).chain([Scope::Mailbox(MailboxId(9))]) {
        assert_eq!(scope_named(&scope_name(scope)), Some(scope));
    }
    for shows in PANES.iter().map(|&(_, shows)| shows).chain([Shows::Note(NoteId(5))]) {
        assert_eq!(pane_name(shows).and_then(|name| pane_named(&name)), Some(shows));
    }
}

#[test]
fn what_a_later_ore_kept_is_left_out_and_a_tab_of_nothing_else_is_home() {
    let unknown = PaneKept { shows: "hologram".to_owned(), share: 2.0, minimized: false };
    let tab = TabKept { panes: vec![unknown], scope: "moon".to_owned(), open: None };
    let restored = KeptWorkspace { tabs: vec![tab], shown: 9 }.restored();
    assert_eq!(laid(&restored), [[(Shows::Page, Stand::Open)]]);
    assert_eq!(restored.tab().left().scope, Scope::AllInboxes);
}

#[test]
fn nothing_kept_opens_as_the_first_time() {
    let restored = KeptWorkspace::default().restored();
    assert_eq!(laid(&restored), laid(&Workspace::default()));
}
