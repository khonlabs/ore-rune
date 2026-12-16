use ore_core::{Action, MailIntent, fixture};
use ore_feature_workspace::{Shows, Workspace};
use rune::{Key, Mods};

use super::*;
use crate::testing::{
    command, demo, press, reading, rows, scene, settle, tab_to, type_key, type_text, window, window_sized,
};

/// What the tab that shows has side by side.
fn open_panes(app: &App) -> Vec<Shows> {
    let panes = app.workspace.tab().panes().iter();
    panes.filter(|pane| pane.stand == Stand::Open).map(|pane| pane.shows).collect()
}

const PERSONAL: Scope = Scope::Mailbox(fixture::PERSONAL_INBOX);
const WORK: Scope = Scope::Mailbox(fixture::WORK_INBOX);

#[test]
fn each_tab_keeps_its_own_place_in_the_mail() {
    let (mut app, read) = reading(PERSONAL);
    let first = app.workspace.tab().id;
    app.new_tab();
    assert_eq!(app.selection, Selection::None, "a new tab is home");
    app.open_scope(WORK);
    message_list::search_for(&mut app, "reader");

    app.show_tab(first);
    assert_eq!((app.scope, app.selection.open()), (PERSONAL, Some(read)));
    assert_eq!(message_list::searched(&app), "");

    assert!(app.step_tab(1));
    assert_eq!(app.scope, WORK);
    assert_eq!(message_list::searched(&app), "reader");
}

#[test]
fn a_message_opens_in_a_tab_of_its_own_and_the_first_tab_stays_where_it_was() {
    let (mut app, read) = reading(PERSONAL);
    let first = app.workspace.tab().id;
    let other = rows(&app)[1];
    app.open_in_tab(other);

    assert_eq!(app.workspace.tabs().len(), 2);
    assert_eq!(open_panes(&app), [Shows::Page]);
    assert_eq!((app.scope, app.selection.open()), (PERSONAL, Some(other)));
    app.show_tab(first);
    assert_eq!(app.selection.open(), Some(read));
}

#[test]
fn what_was_chosen_in_a_tab_and_is_gone_since_isnt_chosen_again() {
    let (mut app, read) = reading(PERSONAL);
    let first = app.workspace.tab().id;
    app.new_tab();
    app.perform(MailIntent::new(Action::DeleteForever, vec![read]));
    assert!(app.store.message(read).is_none());
    app.show_tab(first);
    assert_eq!(app.selection, Selection::None);
    assert_eq!(app.scope, PERSONAL);
}

#[test]
fn closing_a_tab_keeps_what_is_being_written_in_it_in_drafts() {
    let mut app = demo();
    let drafts = |app: &App| {
        let boxes = [fixture::PERSONAL_DRAFTS, fixture::WORK_DRAFTS].map(Scope::Mailbox);
        boxes.into_iter().map(|scope| app.store.messages_in(scope).len()).sum::<usize>()
    };
    app.new_tab();
    let tab = app.workspace.tab().id;
    app.new_message();
    let number = app.dock.front().expect("it is being written").number();
    assert!(composer::insert(&mut app, "Lunch on Friday", 0.0));
    let before = drafts(&app);

    app.close_tab(tab);

    assert_eq!(app.workspace.tabs().len(), 1);
    assert!(app.dock.numbered(number).is_none());
    assert_eq!(drafts(&app), before + 1);
}

#[test]
fn the_last_tab_closed_is_home_again() {
    let (mut app, _) = reading(PERSONAL);
    let tab = app.workspace.tab().id;
    app.close_tab(tab);
    assert_eq!(app.workspace.tabs().len(), 1);
    assert_eq!(open_panes(&app), [Shows::Page]);
    assert_eq!(app.selection, Selection::None);
}

#[test]
fn the_calendar_is_gone_to_where_it_is_open_rather_than_opened_twice() {
    let mut app = demo();
    app.show_half(Half::Calendar);
    assert_eq!((app.half(), app.workspace.tabs().len()), (Half::Calendar, 2));
    app.show_half(Half::Mail);
    assert_eq!((app.half(), app.workspace.tabs().len()), (Half::Mail, 2));
    app.show_half(Half::Calendar);
    assert_eq!((app.half(), app.workspace.tabs().len()), (Half::Calendar, 2));
}

#[test]
fn the_way_back_leads_through_where_the_tab_has_been_past_what_is_gone() {
    let mut app = demo();
    app.open_scope(PERSONAL);
    let [first, second, third] = rows(&app)[..3] else { panic!("the demo has three") };
    for message in [first, second, third] {
        app.open_message(message);
        app.follow_panes(&mut Tx::default());
    }
    app.perform(MailIntent::new(Action::DeleteForever, vec![second]));
    assert!(app.go(Way::Back));
    assert_eq!(app.selection.open(), Some(first), "the second is gone");
    assert!(app.go(Way::Forward));
    assert_eq!(app.selection.open(), Some(third));
    assert!(!app.go(Way::Forward), "that is as far as it goes");
}

#[test]
fn the_composer_in_front_is_the_one_whose_pane_was_used_last() {
    let mut app = demo();
    app.new_message();
    let first = app.dock.front().unwrap();
    app.new_message();
    let second = app.dock.front().unwrap();
    app.follow_panes(&mut Tx::default());
    assert_eq!(app.dock.front(), Some(second));

    app.workspace.open(Shows::Draft(first.number()));
    app.follow_panes(&mut Tx::default());
    assert_eq!(app.dock.front(), Some(first));

    app.new_tab();
    app.follow_panes(&mut Tx::default());
    assert_eq!(app.dock.front(), None, "neither shows here");
}

#[test]
fn close_goes_pane_by_pane_then_tab_by_tab() {
    let (app, _) = reading(PERSONAL);
    let (mut rt, woken) = window(app);
    let close = |rt: &mut rune::Runtime<App>| {
        press(rt, Key::Text("w".to_owned()), command());
        settle(rt, &woken);
    };
    rt.update(|app, _| app.new_tab());
    settle(&mut rt, &woken);
    rt.update(|app, _| app.new_note());
    settle(&mut rt, &woken);
    assert!(matches!(open_panes(&rt.state)[..], [Shows::Page, Shows::Note(_)]));

    close(&mut rt);
    assert_eq!(open_panes(&rt.state), [Shows::Page], "the note, used last");
    close(&mut rt);
    assert_eq!(rt.state.workspace.tabs().len(), 1, "then its tab");
    assert_eq!(open_panes(&rt.state), [Shows::List, Shows::Page]);
}

/// A window wide enough for two messages being written side by side, the second in front, and the
/// panes they are in.
fn two_drafts() -> (rune::Runtime<App>, std::sync::mpsc::Receiver<()>, [Shows; 2]) {
    let mut app = demo();
    app.new_tab();
    app.new_message();
    let first = Shows::Draft(app.dock.front().unwrap().number());
    app.new_message();
    let second = Shows::Draft(app.dock.front().unwrap().number());
    app.workspace.close(Shows::Page);
    let (mut rt, woken) = window_sized(app, (1600.0, 900.0));
    settle(&mut rt, &woken);
    assert_eq!(open_panes(&rt.state), [first, second]);
    (rt, woken, [first, second])
}

#[test]
fn the_keyboard_coming_into_a_message_by_tab_stays_where_it_came_and_types_there() {
    let (mut rt, woken, [first, _]) = two_drafts();
    tab_to(&mut rt, "composer-1-from-trigger");
    settle(&mut rt, &woken);
    assert_eq!(rt.state.workspace.tab().focused().map(|pane| pane.shows), Some(first), "its pane is in use");
    assert_eq!(rt.presented_focus_key(), Some("composer-1-from-trigger"), "a button of it keeps the keyboard");

    press(&mut rt, Key::Tab, Mods::default());
    type_text(&mut rt, "mika");
    settle(&mut rt, &woken);
    let middle = |rect: [f32; 4]| rect[0] + rect[2] / 2.0;
    let elements = rt.elements();
    let typed = elements.iter().find(|element| element.text.as_deref() == Some("mika")).expect("it is typed").rect;
    let pane = rt.state.workspace.tab().pane_showing(first).unwrap().key("pane");
    let [x, _, w, _] = elements.iter().find(|element| element.key.as_ref() == Some(&pane)).expect("its pane").rect;
    assert!((x..x + w).contains(&middle(typed)), "in the message the keyboard came into");
}

#[test]
fn back_passes_over_a_mailbox_that_is_gone() {
    let mut app = demo();
    for scope in [Scope::Flagged, WORK, PERSONAL] {
        app.open_scope(scope);
        app.follow_panes(&mut Tx::default());
    }
    app.store.remove_account(fixture::WORK).unwrap();
    assert!(app.go(Way::Back));
    assert_eq!(app.scope, Scope::Flagged);
}

#[test]
fn what_is_typed_on_a_tabs_home_waits_in_it_and_goes_with_it() {
    let mut app = demo();
    let typed = |app: &App| format!("{:?}", ore_feature_home::HomeHost::home(app)).contains("the lease");
    app.new_tab();
    let asking = app.workspace.tab().id;
    home::type_in(&mut app, "What did Mika say about the lease");
    app.new_tab();
    assert!(!typed(&app), "another tab's home is blank");
    app.step_tab(-1);
    assert!(typed(&app));
    app.close_tab(asking);
    assert!(!format!("{:?}", app.homes).contains("the lease"));
}

#[test]
fn without_panes_to_show_close_is_the_windows_and_the_panes_stay_as_they_were() {
    let mut app = demo();
    app.workspace.open(Shows::Glance);
    app.mail = Mail::Failed("It is damaged.".to_owned());
    let before = open_panes(&app);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    for key in ["w", "t"] {
        press(&mut rt, Key::Text(key.to_owned()), command());
        settle(&mut rt, &woken);
    }
    assert_eq!((open_panes(&rt.state), rt.state.workspace.tabs().len()), (before, 1));
}

#[test]
fn a_message_put_out_of_sight_isnt_filed_by_a_key() {
    let mut app = demo();
    app.open_scope(PERSONAL);
    let message = rows(&app)[0];
    app.open_in_tab(message);
    app.add(Adds::Pane(Shows::Glance));
    let page = app.workspace.tab().pane_showing(Shows::Page).unwrap();
    app.workspace.minimize(page);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let waits =
        |rt: &rune::Runtime<App>| rt.state.store.message(message).unwrap().mailboxes.contains(&fixture::PERSONAL_INBOX);
    type_key(&mut rt, 'e');
    settle(&mut rt, &woken);
    assert!(waits(&rt), "nobody sees it");
    rt.update(|app, _| app.workspace.use_pane(page));
    settle(&mut rt, &woken);
    type_key(&mut rt, 'e');
    settle(&mut rt, &woken);
    assert!(!waits(&rt));
}

#[test]
fn the_assistants_key_brings_back_a_chat_that_waits_for_room() {
    let mut app = scene("autopilot");
    app.workspace = Workspace::default();
    app.open_scope(PERSONAL);
    let message = rows(&app)[0];
    let (mut rt, woken) = window_sized(app, (760.0, 640.0));
    settle(&mut rt, &woken);
    let toggle = |rt: &mut rune::Runtime<App>| {
        press(rt, Key::Text("j".to_owned()), command());
        settle(rt, &woken);
    };
    toggle(&mut rt);
    assert!(rt.state.shows_pane(Shows::Chat));
    rt.update(|app, _| {
        app.workspace.open(Shows::List);
        app.open_message(message);
    });
    settle(&mut rt, &woken);
    assert!(!rt.state.shows_pane(Shows::Chat), "there is no room for it beside the list and the message");
    toggle(&mut rt);
    assert!(rt.state.shows_pane(Shows::Chat), "it comes back rather than close");
    toggle(&mut rt);
    assert!(!rt.state.workspace.tab().has_open(Shows::Chat));
}
