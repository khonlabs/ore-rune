use jiff::civil::date;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::Kind;
use crate::search::tests::window;
use crate::tests::{Host, click, host, settle, shown};

fn type_into(rt: &mut Runtime<Host>, name: &str, words: &str) {
    click(rt, &format!("{KEY}-{name}"));
    rt.key(KeyEvent { key: Key::Text(words.to_owned()), mods: Mods::default() });
    settle(rt);
}

fn field(rt: &Runtime<Host>) -> String {
    rt.state.half.search.field.text.clone()
}

#[test]
fn the_form_writes_what_it_asks_for_into_the_field_and_reads_it_back() {
    let mut rt = window(host(Kind::Week));
    click(&mut rt, &format!("{KEY}-button"));
    assert!(shown(&rt, &format!("{KEY}-form")));
    type_into(&mut rt, "words", "standup");
    type_into(&mut rt, "who", "nok@ore.example");
    type_into(&mut rt, "without", "retro");
    rt.update(|host, _| form_mut(&mut host.half).from.set_value(date_value(date(2026, 12, 1))));
    rt.update(|host, _| form_mut(&mut host.half).to.set_value(date_value(date(2026, 12, 31))));
    settle(&mut rt);
    click(&mut rt, &format!("{KEY}-search"));

    assert!(!shown(&rt, &format!("{KEY}-form")), "Search closes it");
    let typed = "standup from:nok@ore.example OR to:nok@ore.example -retro after:2026-12-01 before:2027-01-01";
    assert_eq!(field(&rt), typed);
    assert!(rt.state.half.is_searching(), "and the field searches for it");

    click(&mut rt, &format!("{KEY}-button"));
    let criteria = rt.state.half.search.options.form.criteria();
    assert_eq!(criteria, Criteria::read(typed), "it opens holding what the field asks for");
    click(&mut rt, &format!("{KEY}-reset"));
    assert_eq!(rt.state.half.search.options.form.criteria(), Criteria::default());
}

#[test]
fn return_in_a_field_searches_and_escape_closes_it_as_it_was() {
    let mut rt = window(host(Kind::Week));
    rt.update(|host, _| host.half.search_for("standup"));
    click(&mut rt, &format!("{KEY}-button"));
    type_into(&mut rt, "without", "late");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(!shown(&rt, &format!("{KEY}-form")));
    assert_eq!(field(&rt), "standup", "closed, it writes nothing");

    click(&mut rt, &format!("{KEY}-button"));
    type_into(&mut rt, "without", "late");
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(field(&rt), "standup -late");
}
