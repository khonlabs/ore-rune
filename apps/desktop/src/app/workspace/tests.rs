use ore_core::{Action, MailIntent, fixture};
use ore_feature_settings::Choice;
use ore_feature_workspace::{Shows, Stand};
use rune::Key;

use super::*;
use crate::testing::{command, demo, press, reading, rows, scene, settle, type_key, window, window_sized};

/// What the tab that shows has side by side.
fn open_panes(app: &App) -> Vec<Shows> {
    let panes = app.workspace.tab().panes();
    panes.filter(|pane| pane.stand == Stand::Open).map(|pane| pane.shows).collect()
}

const PERSONAL: Scope = Scope::Mailbox(fixture::PERSONAL_INBOX);
const WORK: Scope = Scope::Mailbox(fixture::WORK_INBOX);

#[test]
fn each_tab_keeps_its_own_place_in_the_mail() {
    let (mut app, read) = reading(PERSONAL);
    let first = app.workspace.tab().id;
    app.new_tab();
    assert_eq!(app.selection, Selection::None, "a new tab opens on the mail, none of it chosen");
    assert_eq!(open_panes(&app), [Shows::List]);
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
    assert!(app.store.message(other).is_some_and(|message| message.is_read()), "read by being opened");
    app.show_tab(first);
    assert_eq!(app.selection.open(), Some(read));
}

#[test]
fn what_was_chosen_in_a_tab_and_is_gone_since_isnt_chosen_again() {
    let (mut app, read) = reading(PERSONAL);
    let first = app.workspace.tab().id;
    app.new_tab();
    for action in [Action::Trash, Action::DeleteForever] {
        app.perform(MailIntent::one(action, read));
    }
    assert!(app.store.message(read).is_none());
    app.show_tab(first);
    assert_eq!(app.selection, Selection::None);
    assert_eq!(app.scope, PERSONAL);
}

#[test]
fn a_tab_closed_takes_the_person_back_to_where_the_one_beside_it_was() {
    let (mut app, read) = reading(PERSONAL);
    app.new_tab();
    app.open_scope(WORK);
    app.close_tab(app.workspace.tab().id);
    assert_eq!(app.workspace.tabs().len(), 1);
    assert_eq!((app.scope, app.selection.open()), (PERSONAL, Some(read)));
}

#[test]
fn the_page_closed_closes_its_message_as_escape_does_and_one_opened_brings_it_back() {
    let (mut app, read) = reading(PERSONAL);
    let other = rows(&app)[1];
    app.close_pane(Shows::Page);
    assert_eq!((open_panes(&app), app.selection.closed()), (vec![Shows::List], Some(read)));
    app.choose(Event::Step(1));
    assert_eq!((open_panes(&app), app.selection.open()), (vec![Shows::List, Shows::Page], Some(other)));
}

#[test]
fn the_page_is_there_while_anything_is_chosen_and_goes_with_the_last_of_it() {
    let mut app = demo();
    app.open_scope(PERSONAL);
    let ids = rows(&app);
    assert_eq!(open_panes(&app), [Shows::List]);

    app.choose(Event::Check(ids[0]));
    assert_eq!(open_panes(&app), [Shows::List, Shows::Page], "one checked, for what to do with it");
    app.choose(Event::Check(ids[0]));
    assert_eq!(open_panes(&app), [Shows::List]);

    app.open_message(ids[0]);
    app.open_scope(WORK);
    assert_eq!(open_panes(&app), [Shows::List], "another mailbox opens on its list");
}

#[test]
fn the_page_alone_in_its_tab_gives_way_to_the_list_as_its_message_closes() {
    let (mut app, _) = reading(PERSONAL);
    app.open_in_tab(rows(&app)[1]);
    app.choose(Event::Close);
    assert_eq!((open_panes(&app), app.scope), (vec![Shows::List], PERSONAL));
}

#[test]
fn a_message_closed_beside_the_calendar_leaves_the_person_in_the_mail() {
    let mut app = demo();
    app.open_pane(Shows::Calendar);
    app.open_scope(PERSONAL);
    app.open_message(rows(&app)[0]);
    app.choose(Event::Close);
    assert_eq!((open_panes(&app), app.half()), (vec![Shows::List, Shows::Calendar], Half::Mail));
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
fn turning_tabs_off_keeps_the_tab_that_shows_where_the_person_was_in_it() {
    let (mut app, _) = reading(PERSONAL);
    app.new_tab();
    app.open_scope(WORK);
    let other = rows(&app)[0];
    app.open_message(other);
    let shown = app.workspace.tab().id;

    app.make_choice(Choice::WindowTabs(false));
    assert_eq!(app.workspace.tabs().len(), 1);
    assert_eq!(app.workspace.tab().id, shown);
    assert_eq!((app.scope, app.selection.open()), (WORK, Some(other)), "the person stays where they were");

    app.make_choice(Choice::WindowTabs(true));
    assert_eq!(app.workspace.tabs().len(), 1, "turned back on, tabs start from the one there is");
    assert!(app.new_tab());
}

#[test]
fn without_tabs_nothing_opens_another_and_the_calendar_comes_beside_the_mail() {
    let (mut app, read) = reading(PERSONAL);
    app.make_choice(Choice::WindowTabs(false));
    assert!(!app.new_tab());
    app.open_in_tab(rows(&app)[1]);
    assert_eq!(app.workspace.tabs().len(), 1);
    assert_eq!(app.selection.open(), Some(read), "the message open stays open");

    app.show_half(Half::Calendar);
    assert_eq!((app.half(), app.workspace.tabs().len()), (Half::Calendar, 1));
    assert_eq!(open_panes(&app), [Shows::List, Shows::Page, Shows::Calendar]);
    app.show_half(Half::Mail);
    assert_eq!((app.half(), app.workspace.tabs().len()), (Half::Mail, 1));

    // With only the calendar left, the mail comes back beside it.
    app.close_pane(Shows::List);
    app.close_pane(Shows::Page);
    assert_eq!(open_panes(&app), [Shows::Calendar]);
    app.show_half(Half::Mail);
    assert_eq!(open_panes(&app), [Shows::List, Shows::Calendar]);
    assert_eq!(app.half(), Half::Mail);
}

#[test]
fn starting_without_tabs_keeps_the_tab_that_showed() {
    let mut app = demo();
    app.new_tab();
    app.show_half(Half::Calendar);
    app.choices.window_tabs = false;
    app.keep_to_one_tab();
    assert_eq!(app.workspace.tabs().len(), 1);
    assert_eq!(app.half(), Half::Calendar, "the tab that showed is the one kept");
}

#[test]
fn the_close_key_closes_the_tab_that_shows_with_all_its_panes() {
    let (app, read) = reading(PERSONAL);
    let (mut rt, woken) = window(app);
    rt.update(|app, _| {
        app.new_tab();
        app.open_pane(Shows::Calendar);
    });
    settle(&mut rt, &woken);
    press(&mut rt, Key::Text("w".to_owned()), command());
    settle(&mut rt, &woken);
    assert_eq!(rt.state.workspace.tabs().len(), 1);
    assert_eq!((open_panes(&rt.state), rt.state.selection.open()), (vec![Shows::List, Shows::Page], Some(read)));
}

#[test]
fn the_close_key_never_closes_the_last_tab_nor_the_window_with_it() {
    let (app, _) = reading(PERSONAL);
    let (mut rt, woken) = window(app);
    rt.update(|app, _| {
        app.open_pane(Shows::Calendar);
        message_list::search_for(app, "reader");
        app.new_tab();
        app.open_scope(WORK);
    });
    settle(&mut rt, &woken);
    let close = |rt: &mut rune::Runtime<App>| {
        press(rt, Key::Text("w".to_owned()), command());
        settle(rt, &woken);
    };
    close(&mut rt);
    let last = rt.state.workspace.tab().id;
    assert_eq!(rt.state.workspace.tabs().len(), 1);
    assert_eq!(rt.state.closes(), Closes::Tab, "there is yet where the person was to let go of");

    // Once more takes them to every Inbox, and as often as they press it after that, there they stay.
    for _ in 0..3 {
        close(&mut rt);
        assert_eq!((rt.state.workspace.tabs().len(), rt.state.workspace.tab().id), (1, last));
        assert_eq!((open_panes(&rt.state), rt.state.half()), (vec![Shows::List], Half::Mail));
        assert_eq!((rt.state.scope, &rt.state.selection), (Scope::AllInboxes, &Selection::None));
        assert_eq!(message_list::searched(&rt.state), "");
        assert_eq!(rt.state.closes(), Closes::Nothing);
        assert_eq!(rt.shell_request, None, "the window stays");
    }
}

#[test]
fn the_last_tab_on_the_calendar_alone_closes_to_the_mail() {
    let mut app = demo();
    app.show_half(Half::Calendar);
    app.workspace.close_others();
    assert_eq!((open_panes(&app), app.closes()), (vec![Shows::Calendar], Closes::Tab));
    app.close_tab(app.workspace.tab().id);
    assert_eq!((open_panes(&app), app.half(), app.closes()), (vec![Shows::List], Half::Mail, Closes::Nothing));
}

#[test]
fn without_tabs_the_close_key_is_the_windows() {
    let (mut app, read) = reading(PERSONAL);
    app.make_choice(Choice::WindowTabs(false));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    press(&mut rt, Key::Text("w".to_owned()), command());
    assert_eq!(rt.shell_request, Some(rune::Shell::Close));
    assert_eq!(rt.state.selection.open(), Some(read), "where the person was is kept for next time");
}

#[test]
fn without_panes_to_show_close_is_the_windows_and_the_panes_stay_as_they_were() {
    let mut app = demo();
    app.workspace.open(Shows::Calendar);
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
    app.workspace.open(Shows::Chat);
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
fn the_assistants_key_brings_it_back_where_it_waits_for_room() {
    let mut app = scene("assistant");
    app.close_pane(Shows::Chat);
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
