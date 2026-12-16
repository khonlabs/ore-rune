use ore_core::{MailboxId, MessageId};

use super::*;

fn shows(workspace: &Workspace) -> Vec<Shows> {
    workspace.tab().panes().iter().map(|pane| pane.shows).collect()
}

fn focused(workspace: &Workspace) -> Shows {
    workspace.tab().focused().expect("a tab shows something").shows
}

fn reading(message: u64) -> Place {
    Place { scope: Scope::Mailbox(MailboxId(7)), selection: Selection::One(MessageId(message)), ..Place::default() }
}

#[test]
fn a_window_opens_with_the_list_beside_the_page() {
    let workspace = Workspace::default();

    assert_eq!(workspace.tabs().len(), 1);
    assert_eq!(shows(&workspace), [Shows::List, Shows::Page]);
    assert_eq!(focused(&workspace), Shows::Page);
}

#[test]
fn what_a_tab_shows_already_is_used_rather_than_opened_twice() {
    let mut workspace = Workspace::default();
    let chat = workspace.open(Shows::Chat);
    workspace.minimize(chat);
    assert_eq!(focused(&workspace), Shows::Page, "the one used before it");

    assert_eq!(workspace.open(Shows::Chat), chat);
    assert_eq!(shows(&workspace), [Shows::List, Shows::Page, Shows::Chat]);
    assert_eq!(focused(&workspace), Shows::Chat, "back among the others");
}

#[test]
fn a_pane_joins_the_tab_that_shows_and_is_part_of_one_turned_to() {
    let joined = |workspace: &Workspace| workspace.tab().panes().iter().map(|pane| pane.joined).collect::<Vec<_>>();
    let mut workspace = Workspace::default();
    assert_eq!(joined(&workspace), [false, false], "the window opens with them");

    let chat = workspace.open(Shows::Chat);
    assert_eq!(joined(&workspace), [false, false, true]);

    let first = workspace.tab().id;
    workspace.open_tab(&[Shows::List, Shows::Page], Place::default(), Place::default());
    assert_eq!(joined(&workspace), [false, false], "a new tab comes with its own");
    workspace.show_tab(first, Place::default());
    assert_eq!(joined(&workspace), [false, false, false], "the tab has them all when it is turned to");

    workspace.minimize(chat);
    workspace.use_pane(chat);
    assert_eq!(joined(&workspace), [false, false, true], "one put away comes back beside the others");
}

#[test]
fn notes_and_drafts_open_side_by_side_at_the_end() {
    let mut workspace = Workspace::default();
    for what in [Shows::Note(NoteId(1)), Shows::Draft(1), Shows::Note(NoteId(2))] {
        workspace.open(what);
    }

    let opened = [Shows::List, Shows::Page, Shows::Note(NoteId(1)), Shows::Draft(1), Shows::Note(NoteId(2))];
    assert_eq!(shows(&workspace), opened);
}

#[test]
fn the_list_opens_before_the_page_whenever_it_is_opened() {
    let mut workspace = Workspace::default();
    workspace.open_tab(&[], Place::default(), Place::default());
    assert_eq!(shows(&workspace), [Shows::Page]);
    workspace.open(Shows::Note(NoteId(1)));
    workspace.open(Shows::List);

    assert_eq!(shows(&workspace), [Shows::List, Shows::Page, Shows::Note(NoteId(1))]);
}

#[test]
fn a_new_pane_takes_its_usual_share_beside_panes_sized_by_hand() {
    let mut workspace = Workspace::default();
    let ids: Vec<PaneId> = workspace.tab().panes().iter().map(|pane| pane.id).collect();
    workspace.share(&[(ids[0], 0.5), (ids[1], 0.5)]);
    workspace.open(Shows::Chat);

    let shares: Vec<f32> = workspace.tab().panes().iter().map(|pane| pane.share).collect();
    assert_eq!(shares, [2.5, 2.5, 2.0]);
}

#[test]
fn home_turns_into_what_is_begun_there() {
    let mut workspace = Workspace::default();
    workspace.open_tab(&[], Place::default(), Place::default());
    let home = workspace.tab().pane_showing(Shows::Page).expect("home");

    assert_eq!(workspace.turn(home, Shows::Chat), home);
    assert_eq!(shows(&workspace), [Shows::Chat]);
}

#[test]
fn turning_into_what_the_tab_shows_already_uses_that() {
    let mut workspace = Workspace::default();
    let chat = workspace.open(Shows::Chat);
    let page = workspace.tab().pane_showing(Shows::Page).expect("the page");

    assert_eq!(workspace.turn(page, Shows::Chat), chat);
    assert_eq!(shows(&workspace), [Shows::List, Shows::Page, Shows::Chat]);
}

#[test]
fn the_last_open_pane_is_never_minimized() {
    let mut workspace = Workspace::default();
    for shows in [Shows::List, Shows::Page] {
        let id = workspace.tab().pane_showing(shows).expect("it is open");
        workspace.minimize(id);
    }

    assert_eq!(focused(&workspace), Shows::Page);
}

#[test]
fn closing_the_last_pane_leaves_home_and_closing_the_last_open_one_calls_another_back() {
    let mut workspace = Workspace::default();
    let list = workspace.tab().pane_showing(Shows::List).expect("the list");
    workspace.minimize(list);
    workspace.close(Shows::Page);
    assert_eq!((shows(&workspace), focused(&workspace)), (vec![Shows::List], Shows::List));

    workspace.close(Shows::List);
    assert_eq!((shows(&workspace), focused(&workspace)), (vec![Shows::Page], Shows::Page));
}

#[test]
fn a_draft_closes_in_whichever_tab_it_is() {
    let mut workspace = Workspace::default();
    workspace.open(Shows::Draft(4));
    let drafting = workspace.tab().id;
    workspace.open_tab(&[], Place::default(), Place::default());
    assert_eq!(workspace.tab_showing(Shows::Draft(4)), Some(drafting));

    workspace.close(Shows::Draft(4));
    assert_eq!(workspace.tab_showing(Shows::Draft(4)), None);
    assert_eq!(shows(&workspace), [Shows::Page], "the tab that shows is left alone");
}

#[test]
fn each_tab_keeps_where_the_person_left_its_mail() {
    let mut workspace = Workspace::default();
    let first = workspace.tab().id;
    let second = workspace.open_tab(&[], Place::default(), reading(1));

    assert_eq!(workspace.show_tab(first, reading(2)), Some(reading(1)));
    assert_eq!(workspace.show_tab(first, reading(9)), None, "it shows already");
    assert_eq!(workspace.show_tab(second, reading(1)), Some(reading(2)));
}

#[test]
fn closing_the_tab_that_shows_shows_the_one_after_it_else_before() {
    let mut workspace = Workspace::default();
    let first = workspace.tab().id;
    let second = workspace.open_tab(&[], Place::default(), reading(1));
    let third = workspace.open_tab(&[], Place::default(), reading(2));

    let (closed, place) = workspace.close_tab(third).expect("it was open");
    assert_eq!((closed.id, place), (third, Some(reading(2))));
    assert_eq!(workspace.tab().id, second);

    let (_, place) = workspace.close_tab(first).expect("it was open");
    assert_eq!((place, workspace.tab().id), (None, second), "the one that shows stays");
    assert_eq!(workspace.close_tab(first), None);
}

#[test]
fn the_last_tab_is_home_again_when_it_closes() {
    let mut workspace = Workspace::default();
    let only = workspace.tab().id;

    let (_, place) = workspace.close_tab(only).expect("it was open");
    assert_eq!(place, Some(Place::default()));
    assert_eq!((workspace.tabs().len(), shows(&workspace)), (1, vec![Shows::Page]));
}

#[test]
fn stepping_through_the_tabs_goes_round() {
    let mut workspace = Workspace::default();
    let first = workspace.tab().id;
    let second = workspace.open_tab(&[], Place::default(), Place::default());

    assert_eq!((workspace.neighbour(1), workspace.neighbour(-1)), (first, first));
    workspace.move_tab(1, 0);
    assert_eq!(workspace.tabs()[0].id, second);
    assert_eq!(workspace.shown_at(), 0, "the one that shows still does");
}

#[test]
fn panes_move_past_those_put_away() {
    let mut workspace = Workspace::default();
    let chat = workspace.open(Shows::Chat);
    let [list, page] = [Shows::List, Shows::Page].map(|shows| workspace.tab().pane_showing(shows).expect("open"));
    workspace.minimize(page);

    workspace.move_pane(chat, list);
    assert_eq!(shows(&workspace), [Shows::Chat, Shows::List, Shows::Page]);
}

#[test]
fn the_tabs_come_back_as_they_were_kept() {
    let pane = |shows, share, stand| KeptPane { shows, share, stand };
    let panes = vec![pane(Shows::Chat, 1.5, Stand::Open), pane(Shows::List, f32::NAN, Stand::Minimized)];
    let kept = vec![KeptTab { panes, place: reading(3) }, KeptTab::default()];
    let workspace = Workspace::restored(kept, 0);

    let tab = workspace.tab();
    assert_eq!(tab.left(), &reading(3));
    let put: Vec<_> = tab.panes().iter().map(|pane| (pane.shows, pane.stand)).collect();
    assert_eq!(put, [(Shows::Chat, Stand::Open), (Shows::List, Stand::Minimized)], "in the order they lay");
    assert_eq!(tab.panes()[0].share, 1.5);
    assert!(tab.panes()[1].share > 0.0, "a share that can't be read is the usual one");
    assert_eq!(workspace.tabs()[1].panes()[0].shows, Shows::Page, "a tab of nothing is home");

    assert_eq!(Workspace::restored(Vec::new(), 4).tabs().len(), 1);
}
