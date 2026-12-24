use ore_feature_workspace::{PaneId, Tab};

use super::*;

/// What lies in each tab, with whether it is put away.
fn laid(workspace: &Workspace) -> Vec<Vec<(Shows, Stand)>> {
    let panes = |tab: &Tab| tab.panes().map(|pane| (pane.shows, pane.stand)).collect();
    workspace.tabs().iter().map(panes).collect()
}

fn pane(workspace: &Workspace, shows: Shows) -> PaneId {
    workspace.tab().pane_showing(shows).expect("a pane shows it")
}

#[test]
fn the_tabs_come_back_as_they_were_left() {
    let flagged = Place { scope: Scope::Flagged, ..Place::default() };
    let reading = Place {
        scope: Scope::Mailbox(MailboxId(7)),
        selection: Selection::One(MessageId(42)),
        conversation: OpenConversation::taken_up([(MessageId(41), false), (MessageId(42), true)]),
        ..Place::default()
    };
    let mut workspace = Workspace::default();
    workspace.open(Shows::Chat);
    workspace.minimize(pane(&workspace, Shows::List));
    workspace.open_tab(&[Shows::Calendar, Shows::Page], Place::default(), flagged.clone());

    let restored = KeptWorkspace::of(&workspace, &reading).restored();

    assert_eq!(laid(&restored), laid(&workspace), "the page only where a message is open");
    assert_eq!(restored.shown_at(), 1);
    assert_eq!(restored.tab().left(), &reading, "where the person is in the tab that shows");
    assert_eq!(restored.tabs()[0].left(), &flagged, "and where they left the other");
}

#[test]
fn every_scope_and_pane_reads_back_by_its_name() {
    for scope in SCOPES.iter().map(|&(_, scope)| scope).chain([Scope::Mailbox(MailboxId(9))]) {
        assert_eq!(scope_named(&scope_name(scope)), Some(scope));
    }
    for shows in [Shows::List, Shows::Page, Shows::Chat, Shows::Calendar] {
        assert_eq!(pane_named(pane_name(shows)), Some(shows));
    }
}

#[test]
fn what_another_ore_kept_is_left_out_and_a_tab_of_nothing_else_is_on_the_mail() {
    let unknown = PaneKept { shows: "hologram".to_owned(), share: 2.0, minimized: false };
    let tab = TabKept { panes: vec![unknown], scope: "moon".to_owned(), open: None, met: Vec::new() };
    let restored = KeptWorkspace { tabs: vec![tab], shown: 9 }.restored();
    assert_eq!(laid(&restored), [[(Shows::List, Stand::Open)]]);
    assert_eq!(restored.tab().left().scope, Scope::AllInboxes);
}

#[test]
fn a_tab_kept_without_what_the_person_knew_of_its_conversation_still_opens_it() {
    let kept = |open| TabKept { panes: Vec::new(), scope: "flagged".to_owned(), open, met: Vec::new() };
    let mut written = kept(Some(42)).to_prefs_value().unwrap();
    written.as_object_mut().unwrap().retain(|(name, _)| name != "met");
    assert_eq!(TabKept::from_prefs_value(&written), Some(kept(Some(42))));
}

#[test]
fn nothing_kept_opens_as_the_first_time() {
    let restored = KeptWorkspace::default().restored();
    assert_eq!(laid(&restored), laid(&Workspace::default()));
}
