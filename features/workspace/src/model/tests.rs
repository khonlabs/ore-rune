use ore_core::{MailboxId, MessageId};

use super::*;

/// A window whose tab has a message open beside the list.
fn beside_the_list() -> Workspace {
    let mut workspace = Workspace::default();
    workspace.follow(&reading(1).selection);
    workspace
}

fn shows(workspace: &Workspace) -> Vec<Shows> {
    workspace.tab().panes().map(|pane| pane.shows).collect()
}

fn focused(workspace: &Workspace) -> Shows {
    workspace.tab().focused().expect("a tab shows something").shows
}

fn reading(message: u64) -> Place {
    Place { scope: Scope::Mailbox(MailboxId(7)), selection: Selection::One(MessageId(message)), ..Place::default() }
}

#[test]
fn a_window_opens_on_the_list_and_the_page_is_beside_it_only_while_something_is_chosen() {
    let mut workspace = Workspace::default();
    assert_eq!(workspace.tabs().len(), 1);
    assert_eq!(shows(&workspace), [Shows::List]);

    workspace.follow(&Selection::One(MessageId(1)));
    assert_eq!(shows(&workspace), [Shows::List, Shows::Page]);
    assert_eq!(focused(&workspace), Shows::Page);

    for nothing in [Selection::Closed(MessageId(1)), Selection::None] {
        workspace.follow(&nothing);
        assert_eq!(shows(&workspace), [Shows::List]);
    }
}

#[test]
fn the_page_comes_back_where_it_lay_and_as_wide_as_it_was() {
    let mut workspace = beside_the_list();
    let [list, page] = [Shows::List, Shows::Page].map(|shows| workspace.tab().pane_showing(shows).expect("open"));
    workspace.move_pane(page, list);
    workspace.share(&[(page, 0.7), (list, 0.3)]);
    let before = workspace.tab().clone();

    workspace.follow(&Selection::None);
    workspace.follow(&Selection::One(MessageId(2)));
    assert_eq!(shows(&workspace), [Shows::Page, Shows::List]);
    let shares = |tab: &Tab| tab.panes().map(|pane| pane.share).collect::<Vec<_>>();
    assert_eq!(shares(workspace.tab()), shares(&before));
}

#[test]
fn the_list_lies_over_the_pages_place_while_nothing_is_chosen_and_the_rest_stay_as_wide() {
    let mut workspace = beside_the_list();
    let chat = workspace.open(Shows::Chat);
    let list = workspace.tab().pane_showing(Shows::List).expect("the list");
    let span = |workspace: &Workspace, id| {
        let tab = workspace.tab();
        tab.span(tab.pane(id).expect("it is there"))
    };
    assert_eq!((span(&workspace, list), span(&workspace, chat)), (2.0, 2.0));
    workspace.follow(&Selection::None);
    assert_eq!((span(&workspace, list), span(&workspace, chat)), (5.0, 2.0));

    // Shared anew beside the chat, it gives the page its part of what it has.
    workspace.share(&[(list, 0.5), (chat, 0.5)]);
    assert_eq!((span(&workspace, list), span(&workspace, chat)), (3.5, 3.5));
    workspace.follow(&Selection::One(MessageId(1)));
    let page = workspace.tab().pane_showing(Shows::Page).expect("the page");
    let shares = [list, page, chat].map(|id| span(&workspace, id));
    for (share, expected) in shares.into_iter().zip([1.4, 2.1, 3.5]) {
        assert!((share - expected).abs() < 1e-5, "{shares:?}");
    }
}

#[test]
fn a_message_closed_leaves_the_person_in_the_list() {
    let mut workspace = Workspace::default();
    workspace.open(Shows::Calendar);
    workspace.follow(&Selection::One(MessageId(1)));
    assert_eq!(focused(&workspace), Shows::Page);
    workspace.follow(&Selection::None);
    assert_eq!(focused(&workspace), Shows::List, "not in the calendar, used before the message was open");

    // One that goes while they are elsewhere takes them nowhere.
    workspace.follow(&Selection::One(MessageId(1)));
    workspace.open(Shows::Calendar);
    workspace.follow(&Selection::None);
    assert_eq!(focused(&workspace), Shows::Calendar);
}

#[test]
fn the_page_alone_in_its_tab_gives_way_to_the_list_as_its_message_closes() {
    let mut workspace = Workspace::default();
    workspace.open_tab(&[Shows::Page], reading(1), Place::default());
    workspace.follow(&reading(1).selection);
    assert_eq!(shows(&workspace), [Shows::Page]);
    workspace.follow(&Selection::None);
    assert_eq!(shows(&workspace), [Shows::List]);

    // A list put away for the message comes back.
    workspace.follow(&Selection::One(MessageId(1)));
    let list = workspace.tab().pane_showing(Shows::List).expect("the list");
    workspace.minimize(list);
    workspace.follow(&Selection::None);
    assert!(workspace.tab().has_open(Shows::List));
}

#[test]
fn a_page_put_away_stays_so_while_others_are_chosen_and_goes_with_them() {
    let mut workspace = beside_the_list();
    let page = workspace.tab().pane_showing(Shows::Page).expect("the page");
    workspace.minimize(page);
    workspace.follow(&Selection::One(MessageId(2)));
    assert!(!workspace.tab().has_open(Shows::Page));
    workspace.follow(&Selection::None);
    assert_eq!(workspace.tab().pane_showing(Shows::Page), None, "no pill for a page of nothing");
    workspace.follow(&Selection::One(MessageId(2)));
    assert!(workspace.tab().has_open(Shows::Page));
}

#[test]
fn what_a_tab_shows_already_is_used_rather_than_opened_twice() {
    let mut workspace = beside_the_list();
    let chat = workspace.open(Shows::Chat);
    workspace.minimize(chat);
    assert_eq!(focused(&workspace), Shows::Page, "the one used before it");

    assert_eq!(workspace.open(Shows::Chat), chat);
    assert_eq!(shows(&workspace), [Shows::List, Shows::Page, Shows::Chat]);
    assert_eq!(focused(&workspace), Shows::Chat, "back among the others");
}

#[test]
fn a_pane_joins_the_tab_that_shows_and_is_part_of_one_turned_to() {
    let joined = |workspace: &Workspace| workspace.tab().panes().map(|pane| pane.joined).collect::<Vec<_>>();
    let mut workspace = Workspace::default();
    assert_eq!(joined(&workspace), [false], "the window opens with the list");

    workspace.follow(&reading(1).selection);
    let chat = workspace.open(Shows::Chat);
    assert_eq!(joined(&workspace), [false, true, true]);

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
fn what_goes_with_the_mail_opens_at_the_end_in_the_order_it_is_opened() {
    let mut workspace = beside_the_list();
    for what in [Shows::Calendar, Shows::Chat] {
        workspace.open(what);
    }

    assert_eq!(shows(&workspace), [Shows::List, Shows::Page, Shows::Calendar, Shows::Chat]);
}

#[test]
fn the_list_opens_before_the_page_whenever_it_is_opened() {
    let mut workspace = Workspace::default();
    workspace.open_tab(&[Shows::Page], Place::default(), Place::default());
    workspace.open(Shows::Chat);
    workspace.open(Shows::List);

    assert_eq!(shows(&workspace), [Shows::List, Shows::Page, Shows::Chat]);
}

#[test]
fn a_new_pane_takes_its_usual_share_beside_panes_sized_by_hand() {
    let mut workspace = beside_the_list();
    let ids: Vec<PaneId> = workspace.tab().panes().map(|pane| pane.id).collect();
    workspace.share(&[(ids[0], 0.5), (ids[1], 0.5)]);
    workspace.open(Shows::Chat);

    let shares: Vec<f32> = workspace.tab().panes().map(|pane| pane.share).collect();
    assert_eq!(shares, [2.5, 2.5, 2.0]);
}

#[test]
fn the_last_open_pane_is_never_minimized() {
    let mut workspace = beside_the_list();
    for shows in [Shows::List, Shows::Page] {
        let id = workspace.tab().pane_showing(shows).expect("it is open");
        workspace.minimize(id);
    }

    assert_eq!(focused(&workspace), Shows::Page);
}

#[test]
fn closing_the_last_pane_leaves_the_mail_and_closing_the_last_open_one_calls_another_back() {
    let mut workspace = Workspace::default();
    let list = workspace.tab().pane_showing(Shows::List).expect("the list");
    workspace.open(Shows::Chat);
    workspace.minimize(list);
    workspace.close(Shows::Chat);
    assert_eq!((shows(&workspace), focused(&workspace)), (vec![Shows::List], Shows::List));

    workspace.close(Shows::List);
    assert_eq!((shows(&workspace), focused(&workspace)), (vec![Shows::List], Shows::List));
    assert_ne!(workspace.tab().pane_showing(Shows::List), Some(list), "one opened anew");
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

    assert_eq!(workspace.close_tab(third), Some(reading(2)));
    assert_eq!(workspace.tab().id, second);

    assert_eq!(workspace.close_tab(first), None);
    assert_eq!((workspace.tabs().len(), workspace.tab().id), (1, second), "the one that shows stays");
}

#[test]
fn the_only_tab_closed_starts_over_on_the_list_and_stays() {
    let mut workspace = beside_the_list();
    workspace.open(Shows::Chat);
    workspace.open(Shows::Calendar);
    let only = workspace.tab().id;

    assert_eq!(workspace.close_tab(only), Some(Place::default()));
    assert_eq!((workspace.tabs().len(), workspace.tab().id), (1, only));
    assert_eq!((shows(&workspace), focused(&workspace)), (vec![Shows::List], Shows::List));
}

#[test]
fn the_only_tab_closed_shows_the_list_whatever_it_had() {
    let list_minimized = {
        let mut workspace = beside_the_list();
        workspace.minimize(workspace.tab().pane_showing(Shows::List).expect("the list"));
        workspace
    };
    let alone = |shows| {
        let mut workspace = Workspace::default();
        workspace.open_tab(&[shows], reading(1), Place::default());
        workspace.close_others();
        workspace
    };
    for mut workspace in [list_minimized, alone(Shows::Page), alone(Shows::Calendar), alone(Shows::Chat)] {
        workspace.close_tab(workspace.tab().id);
        assert_eq!((shows(&workspace), focused(&workspace)), (vec![Shows::List], Shows::List));
        workspace.follow(&reading(2).selection);
        assert_eq!(shows(&workspace), [Shows::List, Shows::Page], "a message opens beside it");
    }
}

#[test]
fn the_only_tab_closed_keeps_the_width_the_person_gave_the_page() {
    let mut workspace = beside_the_list();
    let [list, page] = [Shows::List, Shows::Page].map(|shows| workspace.tab().pane_showing(shows).expect("open"));
    workspace.share(&[(list, 0.3), (page, 0.7)]);
    let before: Vec<f32> = workspace.tab().panes().map(|pane| pane.share).collect();

    workspace.close_tab(workspace.tab().id);
    workspace.follow(&reading(2).selection);
    assert_eq!(workspace.tab().panes().map(|pane| pane.share).collect::<Vec<_>>(), before);
}

#[test]
fn closing_the_others_keeps_the_tab_that_shows_as_it_was() {
    let mut workspace = Workspace::default();
    workspace.open_tab(&[Shows::Calendar], Place::default(), reading(1));
    let middle = workspace.open_tab(&[], Place::default(), reading(2));
    workspace.follow(&reading(4).selection);
    workspace.open(Shows::Chat);
    workspace.open_tab(&[], Place::default(), reading(3));
    workspace.show_tab(middle, reading(4));

    workspace.close_others();
    assert_eq!(workspace.tabs().len(), 1);
    assert_eq!(workspace.tab().id, middle);
    assert_eq!(shows(&workspace), [Shows::List, Shows::Page, Shows::Chat], "its panes stay");
    assert_eq!(workspace.neighbour(1), middle, "there is no other to go to");

    workspace.close_others();
    assert_eq!((workspace.tabs().len(), workspace.tab().id), (1, middle), "alone, it stays");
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
    let mut workspace = beside_the_list();
    let chat = workspace.open(Shows::Chat);
    let [list, page] = [Shows::List, Shows::Page].map(|shows| workspace.tab().pane_showing(shows).expect("open"));
    workspace.minimize(page);

    workspace.move_pane(chat, list);
    assert_eq!(shows(&workspace), [Shows::Chat, Shows::List, Shows::Page]);
}

#[test]
fn the_tabs_come_back_as_they_were_kept() {
    let pane = |shows, share, stand| KeptPane { shows, share, stand };
    let panes = vec![
        pane(Shows::Chat, 1.5, Stand::Open),
        pane(Shows::List, f32::NAN, Stand::Minimized),
        pane(Shows::Page, 3.0, Stand::Open),
    ];
    let kept = vec![KeptTab { panes, place: reading(3) }, KeptTab::default()];
    let workspace = Workspace::restored(kept, 0);

    let tab = workspace.tab();
    assert_eq!(tab.left(), &reading(3));
    let put: Vec<_> = tab.panes().map(|pane| (pane.shows, pane.stand)).collect();
    let laid = [(Shows::Chat, Stand::Open), (Shows::List, Stand::Minimized), (Shows::Page, Stand::Open)];
    assert_eq!(put, laid, "in the order they lay");
    let shares: Vec<f32> = tab.panes().map(|pane| pane.share).collect();
    assert_eq!(shares[0], 1.5);
    assert!(shares[1] > 0.0, "a share that can't be read is the usual one");
    let nothing: Vec<_> = workspace.tabs()[1].panes().map(|pane| pane.shows).collect();
    assert_eq!(nothing, [Shows::List], "a tab of nothing is on the mail");

    assert_eq!(Workspace::restored(Vec::new(), 4).tabs().len(), 1);
}

#[test]
fn a_page_kept_with_nothing_chosen_waits_for_a_message_as_wide_as_it_was() {
    let mut workspace = beside_the_list();
    let [list, page] = [Shows::List, Shows::Page].map(|shows| workspace.tab().pane_showing(shows).expect("open"));
    workspace.share(&[(list, 0.25), (page, 0.75)]);
    workspace.follow(&Selection::None);

    let kept = KeptTab { panes: workspace.tab().kept().collect(), place: Place::default() };
    let mut restored = Workspace::restored(vec![kept], 0);
    assert_eq!(shows(&restored), [Shows::List]);
    restored.follow(&Selection::One(MessageId(1)));
    let shares: Vec<f32> = restored.tab().panes().map(|pane| pane.share).collect();
    assert_eq!(shares, [1.25, 3.75]);

    // As an earlier Ore kept it, open on nothing, and alone in its tab.
    let page = KeptPane { shows: Shows::Page, share: 3.0, stand: Stand::Open };
    let restored = Workspace::restored(vec![KeptTab { panes: vec![page], place: Place::default() }], 0);
    assert_eq!(shows(&restored), [Shows::List]);
}
