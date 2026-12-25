use ore_core::formatting::{Line, Mark, Marked};
use ore_core::{Account, Formatting, fixture};
use rune::{Key, Runtime};

use super::*;
use crate::tests::{Host, click, command, enter, only, settle, type_text, writing_new};

/// A new message saying `text`, the keyboard in it with all of it selected.
fn writing(text: &str) -> Runtime<Host> {
    let mut rt = writing_new();
    rt.update(|host, _| {
        let id = host.dock.expanded().expect("expanded");
        let writing = host.dock.writing_mut(id).unwrap();
        writing.focus(Field::Body);
    });
    type_text(&mut rt, text);
    select(&mut rt, 0..text.len());
    rt
}

fn select(rt: &mut Runtime<Host>, range: std::ops::Range<usize>) {
    rt.update(|host, _| {
        let id = host.dock.expanded().expect("expanded");
        host.dock.edit_mut(id, Field::Body).unwrap().set_selection(range.start, range.end);
    });
    settle(rt);
}

fn kept(rt: &Runtime<Host>) -> &Formatting {
    &only(rt).draft.formatting
}

fn marked(range: std::ops::Range<usize>, mark: Mark) -> Marked {
    Marked { range, mark }
}

/// Whether `format` shows on where the caret is in the message.
fn on(rt: &Runtime<Host>, format: Format) -> bool {
    format.is_on(only(rt).edit(Field::Body))
}

#[test]
fn the_bar_marks_what_is_selected_and_shows_what_is_on_and_the_draft_keeps_it() {
    let mut rt = writing("Lunch on Friday");
    click(&mut rt, "composer-1-format-bold");
    assert_eq!(kept(&rt).marks, [marked(0..15, Mark::Bold)]);
    assert!(on(&rt, Format::Bold), "its button shows pressed");
    assert!(only(&rt).saving.due().is_some(), "and kept so");

    select(&mut rt, 9..15);
    click(&mut rt, "composer-1-format-italic");
    click(&mut rt, "composer-1-format-underline");
    click(&mut rt, "composer-1-format-strike");
    let marks: Vec<&Mark> = kept(&rt).marks.iter().filter(|m| m.range == (9..15)).map(|m| &m.mark).collect();
    assert_eq!(marks.len(), 3, "{:?}", kept(&rt).marks);
    click(&mut rt, "composer-1-format-clear");
    assert_eq!(kept(&rt).marks, [marked(0..9, Mark::Bold)], "taken off what is selected alone");
}

#[test]
fn formatting_keys_work_in_the_message_and_leave_the_other_fields_theirs() {
    let mut rt = writing("Lunch");
    command(&mut rt, Key::Text("b".to_owned()), false, false);
    assert_eq!(kept(&rt).marks, [marked(0..5, Mark::Bold)], "⌘B");
    command(&mut rt, Key::Text("8".to_owned()), true, false);
    assert_eq!(kept(&rt).lines, [Line::Bullet(0)], "⇧⌘8");

    rt.update(|host, _| host.dock.writing_mut(host.dock.expanded().unwrap()).unwrap().focus(Field::Subject));
    settle(&mut rt);
    command(&mut rt, Key::Text("7".to_owned()), true, false);
    assert_eq!(kept(&rt).lines, [Line::Bullet(0)], "not the message's while the subject has the keyboard");
}

#[test]
fn lists_nest_a_level_more_and_less_and_quotes_set_lines_apart() {
    let mut rt = writing("Agenda\nColours\nType");
    select(&mut rt, 7..18);
    click(&mut rt, "composer-1-format-numbered");
    assert_eq!(kept(&rt).lines, [Line::Paragraph, Line::Numbered(0), Line::Numbered(0)]);
    click(&mut rt, "composer-1-format-indent-more");
    assert_eq!(kept(&rt).lines, [Line::Paragraph, Line::Numbered(1), Line::Numbered(1)]);
    click(&mut rt, "composer-1-format-indent-less");
    click(&mut rt, "composer-1-format-bulleted");
    assert_eq!(kept(&rt).lines, [Line::Paragraph, Line::Bullet(0), Line::Bullet(0)]);
    select(&mut rt, 0..0);
    click(&mut rt, "composer-1-format-quote");
    assert_eq!(kept(&rt).lines, [Line::Quote, Line::Bullet(0), Line::Bullet(0)]);
}

#[test]
fn text_takes_a_colour_from_the_menu_and_default_takes_it_off() {
    let mut rt = writing("Urgent");
    click(&mut rt, "composer-1-format-color");
    click(&mut rt, "composer-1-color-red");
    assert_eq!(kept(&rt).marks, [marked(0..6, Mark::Color("#d93025".to_owned()))]);
    assert!(rt.find("composer-1-color-menu").is_none() || rt.find("composer-1-color-red").is_none(), "closed");
    click(&mut rt, "composer-1-format-color");
    click(&mut rt, "composer-1-color-default");
    assert!(kept(&rt).marks.is_empty());
}

#[test]
fn a_link_goes_over_what_is_selected_or_is_its_own_address_and_comes_off() {
    let mut rt = writing("See the plan");
    select(&mut rt, 8..12);
    click(&mut rt, "composer-1-format-link");
    let at = |key: &str| rt.presented(key).unwrap_or_else(|| panic!("{key} asks where it goes")).0;
    let ([left, _, wide, _], [starts, _, spans, _]) = (at("composer-1-link-dialog"), at("composer-1-link-address"));
    assert!(left < starts && starts + spans < left + wide, "the field keeps off the dialog's edges");
    type_text(&mut rt, "ore.example/plan");
    click(&mut rt, "composer-1-link-apply");
    assert_eq!(kept(&rt).marks, [marked(8..12, Mark::Link("https://ore.example/plan".to_owned()))]);

    select(&mut rt, 10..10);
    click(&mut rt, "composer-1-format-link");
    click(&mut rt, "composer-1-link-remove");
    assert!(kept(&rt).marks.is_empty(), "the link the caret was on came off");

    select(&mut rt, 12..12);
    click(&mut rt, "composer-1-format-link");
    type_text(&mut rt, "nok@ore.example");
    click(&mut rt, "composer-1-link-apply");
    assert_eq!(only(&rt).draft.text, "See the plannok@ore.example");
    assert_eq!(kept(&rt).marks, [marked(12..27, Mark::Link("mailto:nok@ore.example".to_owned()))]);
}

#[test]
fn formatting_options_hide_the_bar_and_show_it_again() {
    let mut rt = writing_new();
    assert!(rt.find("composer-1-format-bar").is_some(), "as Gmail shows it");
    click(&mut rt, "composer-1-formatting");
    assert!(rt.find("composer-1-format-bar").is_none());
    click(&mut rt, "composer-1-formatting");
    assert!(rt.find("composer-1-format-bar").is_some());
}

#[test]
fn a_draft_opens_formatted_as_it_was_kept_and_its_formatting_follows_a_new_signature() {
    let store = fixture::demo();
    let account: &Account = store.accounts().first().expect("an account");
    let mut draft = ore_core::Draft::start(ore_core::DraftId::new("d"), &ore_core::Prefill::default(), account);
    draft.text = format!("Lunch\n{}", draft.text);
    draft.formatting = Formatting { marks: vec![marked(0..5, Mark::Bold)], lines: vec![Line::Bullet(0)] };
    let mut writing = Writing::new(draft, None);
    let body = writing.edit(Field::Body);
    assert!(body.marks().iter().any(|m| m.range() == (0..5) && m.mark == rune::Mark::Bold));
    assert_eq!(body.blocks()[0], Block::Bullet(0));
    assert_eq!(of(body), writing.draft.formatting);

    let other = store.accounts().iter().find(|other| other.id != account.id && other.signature != account.signature);
    let other = other.expect("another account, signed otherwise");
    writing.send_from(other, &other.email, 1.0);
    assert!(writing.draft.text.starts_with("Lunch\n"), "{:?}", writing.draft.text);
    assert_eq!(of(writing.edit(Field::Body)), writing.draft.formatting, "the message shows what the draft keeps");
    assert_eq!(writing.draft.formatting.marks, [marked(0..5, Mark::Bold)], "the person's own, kept");
    assert_eq!(writing.draft.formatting.line(0), Line::Bullet(0));
}

/// ⌘Z.
fn undo(rt: &mut Runtime<Host>) {
    command(rt, Key::Text("z".to_owned()), false, false);
}

#[test]
fn formatting_undone_goes_from_the_draft_too_and_done_again_comes_back() {
    let mut rt = writing("Lunch");
    command(&mut rt, Key::Text("b".to_owned()), false, false);
    crate::poll(&mut rt.state, 10.0);
    assert_eq!(kept(&rt).marks, [marked(0..5, Mark::Bold)]);

    undo(&mut rt);
    crate::poll(&mut rt.state, 11.0);
    assert!(!on(&rt, Format::Bold), "the message shows it undone");
    assert!(kept(&rt).marks.is_empty(), "{:?}", kept(&rt).marks);
    assert!(only(&rt).saving.due().is_some(), "to be kept so");

    command(&mut rt, Key::Text("z".to_owned()), true, false);
    crate::poll(&mut rt.state, 12.0);
    assert_eq!(kept(&rt).marks, [marked(0..5, Mark::Bold)]);
}

#[test]
fn return_on_an_empty_item_ends_the_list_in_the_draft_as_it_does_on_screen() {
    let mut rt = writing("Agenda");
    click(&mut rt, "composer-1-format-bulleted");
    select(&mut rt, 6..6);
    enter(&mut rt);
    enter(&mut rt);
    crate::poll(&mut rt.state, 10.0);
    let body = only(&rt).edit(Field::Body);
    assert_eq!(of(body).lines, [Line::Bullet(0)], "the list ended on screen");
    assert_eq!(kept(&rt).lines, [Line::Bullet(0)]);
}

#[test]
fn what_was_undone_the_moment_before_sending_goes_undone() {
    let mut rt = writing("Lunch");
    command(&mut rt, Key::Text("b".to_owned()), false, false);
    rt.update(|host, _| {
        let id = host.dock.expanded().expect("expanded");
        let writing = host.dock.writing_mut(id).unwrap();
        writing.edit_mut(Field::To).insert("nok@ore.example");
        writing.typed(Field::To, 0.0);
        writing.draft.subject = "Lunch".to_owned();
        writing.edit_mut(Field::Body).undo();
        crate::leaving::send(host, id);
    });
    let sent = rt.state.sent.last().expect("sent");
    assert!(sent.formatting.marks.is_empty(), "{:?}", sent.formatting.marks);
}

#[test]
fn a_line_break_in_an_item_is_kept_in_it() {
    let mut rt = writing("Agenda");
    click(&mut rt, "composer-1-format-bulleted");
    select(&mut rt, 6..6);
    rt.key(rune::KeyEvent { key: Key::Enter, mods: rune::Mods { shift: true, ..rune::Mods::default() } });
    settle(&mut rt);
    type_text(&mut rt, "for Friday");
    enter(&mut rt);
    type_text(&mut rt, "Lunch");
    let lines = [Line::Bullet(0), Line::Continued, Line::Bullet(0)];
    assert_eq!(kept(&rt).lines, lines);
    let draft = &only(&rt).draft;
    assert_eq!(of(&edit(&draft.text, &draft.formatting)), draft.formatting, "and opens again as it was");
}

#[test]
fn what_is_put_over_a_list_goes_on_in_its_items_and_undoes_as_one_step() {
    let was = Formatting { marks: Vec::new(), lines: vec![Line::Bullet(0), Line::Continued, Line::Bullet(0)] };
    let mut body = edit("lunch\nat noon\nplan", &was);
    put_over(&mut body, 0..18, "Lunch\nAt noon\nThe plan", &was);
    assert_eq!((body.text.as_str(), of(&body)), ("Lunch\nAt noon\nThe plan", was.clone()));
    assert_eq!(body.selected(), "Lunch\nAt noon\nThe plan");
    body.undo();
    assert_eq!((body.text.as_str(), of(&body)), ("lunch\nat noon\nplan", was.clone()));
    body.redo();
    assert_eq!((body.text.as_str(), of(&body)), ("Lunch\nAt noon\nThe plan", was));
}

#[test]
fn words_put_over_part_of_a_line_leave_the_line_and_what_is_beside_them() {
    let bold = |range| Marked { range, mark: Mark::Bold };
    let was = Formatting { marks: vec![bold(0..5)], lines: vec![Line::Bullet(0)] };
    let mut body = edit("Lunch on friday", &was);
    put_over(&mut body, 9..15, "Friday", &Formatting::default());
    assert_eq!((body.text.as_str(), of(&body)), ("Lunch on Friday", was));
}
