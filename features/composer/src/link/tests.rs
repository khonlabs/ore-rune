use ore_core::formatting::Mark;
use rune::{ClipboardContent, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::tests::{Host, command, enter, only, settle, type_text, writing_new};

#[test]
fn an_address_goes_to_the_web_unless_it_says_otherwise_or_names_a_mailbox() {
    assert_eq!(href("ore.example/plan").as_deref(), Some("https://ore.example/plan"));
    assert_eq!(href(" https://ore.example ").as_deref(), Some("https://ore.example"));
    assert_eq!(href("http://ore.example").as_deref(), Some("http://ore.example"));
    assert_eq!(href("nok@ore.example").as_deref(), Some("mailto:nok@ore.example"));
    assert_eq!(href("mailto:nok@ore.example").as_deref(), Some("mailto:nok@ore.example"));
    assert_eq!(href("localhost:8080").as_deref(), Some("https://localhost:8080"));
    assert_eq!(href(""), None);
    assert_eq!(href("not an address"), None);
}

/// The words of each link in the message, and where it goes.
fn links(rt: &Runtime<Host>) -> Vec<(String, String)> {
    let draft = &only(rt).draft;
    let of = |mark: &Mark| match mark {
        Mark::Link(href) => Some(href.clone()),
        _ => None,
    };
    let marks = draft.formatting.marks.iter();
    marks.filter_map(|marked| Some((draft.text[marked.range.clone()].to_owned(), of(&marked.mark)?))).collect()
}

fn in_the_message() -> Runtime<Host> {
    let mut rt = writing_new();
    rt.update(|host, _| {
        let id = host.dock.composers()[0].id;
        host.dock.writing_mut(id).unwrap().focus(Field::Body);
    });
    settle(&mut rt);
    rt
}

#[test]
fn what_is_typed_after_a_link_is_not_part_of_it() {
    let mut rt = in_the_message();
    type_text(&mut rt, "See ");
    command(&mut rt, Key::Text("k".to_owned()), false, false);
    settle(&mut rt);
    type_text(&mut rt, "ore.example");
    enter(&mut rt);
    settle(&mut rt);
    type_text(&mut rt, " today");
    let link = [("ore.example".to_owned(), "https://ore.example".to_owned())];
    assert_eq!(only(&rt).draft.text, "See ore.example today");
    assert_eq!(links(&rt), link);

    // Nor is what goes in there later, and what goes in amid its words is.
    for _ in 0.." today".len() {
        rt.key(KeyEvent { key: Key::Left, mods: Mods::default() });
    }
    type_text(&mut rt, ",");
    assert_eq!(links(&rt), link);
    for _ in 0..3 {
        rt.key(KeyEvent { key: Key::Left, mods: Mods::default() });
    }
    type_text(&mut rt, "-");
    assert_eq!(links(&rt), [("ore.examp-le".to_owned(), "https://ore.example".to_owned())]);
}

#[test]
fn what_follows_a_link_pasted_is_not_part_of_it() {
    let mut rt = in_the_message();
    rt.paste_content(ClipboardContent::new("Ore").with_html(r#"<a href="https://ore.example/">Ore</a>"#));
    settle(&mut rt);
    rt.paste(" and");
    settle(&mut rt);
    type_text(&mut rt, " more");
    assert_eq!(only(&rt).draft.text, "Ore and more");
    assert_eq!(links(&rt), [("Ore".to_owned(), "https://ore.example/".to_owned())]);
}
