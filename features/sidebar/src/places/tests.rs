use ore_core::{Scope, fixture};
use ore_ui::{Contrast, surface};
use rune::{Cx, El, ElementInfo, Env, Runtime, col};

use super::*;
use crate::Arrangement;
use crate::tests::{Host, host, settle};

/// The places on a dock, as the window's rail holds them, while the window shows mail.
fn view(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(true, Contrast::Standard);
    let dock = surface::dock(&scheme.kit, col().children(places(host, scheme, true))).key("dock");
    rune_kit::root(col().padding(24.0).child(dock), Vec::new())
}

fn dock(arrangement: Arrangement) -> Runtime<Host> {
    let mut rt =
        Runtime::new(host(fixture::demo(), arrangement), view, (120.0, 400.0), Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

fn place(rt: &Runtime<Host>, scope: Scope) -> ElementInfo {
    let key = place_key(scope);
    let found = rt.elements().into_iter().find(|element| !element.exiting && element.key.as_deref() == Some(&*key));
    found.unwrap_or_else(|| panic!("{key} is on the dock"))
}

#[test]
fn each_view_across_the_accounts_has_a_place_in_the_persons_order() {
    let kept = ["all-mail", "flagged"].map(str::to_owned);
    let rt = dock(Arrangement::restore(&kept, []));

    let down =
        [Scope::AllMail, Scope::Flagged, Scope::AllInboxes, Scope::AllSent].map(|scope| place(&rt, scope).rect[1]);
    assert!(down.is_sorted_by(|above, below| above < below), "top to bottom as the sidebar lists them: {down:?}");
}

/// Whether `scope`'s place is the one in ink: filled, where the others are bare glyphs.
fn in_ink(rt: &Runtime<Host>, scope: Scope) -> bool {
    place(rt, scope).fill.a > 0.5
}

#[test]
fn the_place_of_the_open_scope_is_the_one_in_ink_and_a_press_on_another_goes_there() {
    let mut rt = dock(Arrangement::default());
    assert!(in_ink(&rt, Scope::AllInboxes) && !in_ink(&rt, Scope::Flagged));

    rt.click(&place_key(Scope::Flagged));
    settle(&mut rt);

    assert_eq!(rt.state.scope, Scope::Flagged);
    assert!(in_ink(&rt, Scope::Flagged) && !in_ink(&rt, Scope::AllInboxes));
}

#[test]
fn a_place_says_what_it_goes_to_and_how_much_waits_there() {
    let rt = dock(Arrangement::default());
    let store = &rt.state.store;
    let (unread, flagged) = (store.unread_count(Scope::AllInboxes), store.messages_in(Scope::Flagged).len());
    assert!(unread > 0 && flagged > 0, "the demo has unread mail and flagged mail");

    assert_eq!(place(&rt, Scope::AllInboxes).label.as_deref(), Some(&*format!("All Inboxes, {unread}")));
    assert_eq!(place(&rt, Scope::Flagged).label.as_deref(), Some(&*format!("Flagged, {flagged}")));
    assert_eq!(place(&rt, Scope::AllMail).label.as_deref(), Some("All Mail"), "no count where it would be noise");
}

#[test]
fn only_a_view_across_accounts_has_a_place() {
    assert!(has_place(Scope::AllInboxes) && has_place(Scope::Flagged) && has_place(Scope::AllSent));
    assert!(has_place(Scope::AllMail));
    assert!(!has_place(Scope::Mailbox(fixture::PERSONAL_INBOX)), "an account's own mailbox is the sidebar's");
}
