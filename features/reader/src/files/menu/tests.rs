use ore_core::{Attachment, MessageId};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::tests::{Host, carrying, offering, secondary_press, settle, tab_to};

/// A message with these files, PDFs, open: its files are parts 2 on.
fn with_files(names: &[&str]) -> (Runtime<Host>, MessageId) {
    let files = names.iter().enumerate().map(|(n, name)| Attachment {
        part: (n + 2).to_string(),
        name: (*name).to_owned(),
        mime_type: "application/pdf".to_owned(),
        size: 1_000,
        ..Attachment::default()
    });
    carrying(files.collect::<Vec<_>>(), (900.0, 700.0))
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    rt.click(key);
    settle(rt);
}

fn press(rt: &mut Runtime<Host>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

#[test]
fn a_files_menu_opens_and_saves_it() {
    let (mut rt, message) = with_files(&["notes.pdf"]);
    let (tile, file) = (file_key(message, "2"), (message, "2".to_owned()));
    secondary_press(&mut rt, &tile);
    assert!(rt.find("reader-file-menu-open").is_some());
    click(&mut rt, "reader-file-menu-save");
    assert_eq!(rt.state.saved_files, std::slice::from_ref(&file));
    assert!(rt.find("reader-file-menu-open").is_none(), "choosing closes the menu");

    secondary_press(&mut rt, &tile);
    click(&mut rt, "reader-file-menu-open");
    assert_eq!(rt.state.opened_files, [file]);
    assert!(!rt.state.reader.is_asking());
}

#[test]
fn a_files_menu_opens_by_its_keys_and_gives_the_keys_back() {
    let (mut rt, message) = with_files(&["notes.pdf"]);
    let tile = file_key(message, "2");
    for (key, mods) in
        [(Key::ContextMenu, Mods::default()), (Key::Function(10), Mods { shift: true, ..Mods::default() })]
    {
        tab_to(&mut rt, &tile);
        press(&mut rt, key.clone(), mods);
        assert!(rt.find("reader-file-menu-open").is_some(), "{key:?} opens the menu");
        press(&mut rt, Key::Escape, Mods::default());
        assert!(rt.find("reader-file-menu-open").is_none());
        assert_eq!(rt.presented_focus_key(), Some(tile.as_str()), "back on the file");
    }
}

#[test]
fn a_files_menu_saves_all_of_its_messages_files_where_there_are_more() {
    let (mut rt, message) = with_files(&["notes.pdf", "plan.pdf"]);
    secondary_press(&mut rt, &file_key(message, "3"));
    click(&mut rt, "reader-file-menu-save-all");
    assert_eq!(rt.state.saved_all, [message]);
    assert!(rt.state.saved_files.is_empty());

    let (mut rt, message) = with_files(&["notes.pdf"]);
    secondary_press(&mut rt, &file_key(message, "2"));
    assert!(rt.find("reader-file-menu-save").is_some() && rt.find("reader-file-menu-save-all").is_none());
}

#[test]
fn a_files_menu_gives_it_to_the_assistant_once_there_is_one_to_read_it() {
    let (mut rt, message) = with_files(&["notes.pdf"]);
    let tile = file_key(message, "2");
    for offer in [Offer::Off, Offer::Unready] {
        rt.update(|host, _| host.assistant = offering(offer));
        secondary_press(&mut rt, &tile);
        assert!(rt.find("reader-file-menu-open").is_some());
        assert!(rt.find("reader-file-menu-assistant").is_none(), "{offer:?}");
        press(&mut rt, Key::Escape, Mods::default());
    }

    rt.update(|host, _| host.assistant = offering(Offer::Ready));
    secondary_press(&mut rt, &tile);
    click(&mut rt, "reader-file-menu-assistant");
    assert_eq!(rt.state.files_added_to_assistant, [(message, "2".to_owned())]);
    assert!(rt.find("reader-file-menu-open").is_none(), "choosing closes the menu");
    assert!(rt.state.opened_files.is_empty() && rt.state.saved_files.is_empty());
}
