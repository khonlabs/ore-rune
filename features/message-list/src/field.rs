//! The search field at the top of the list and, while a search is on and the open scope isn't
//! All Mail, the choice of where it looks.
//!
//! Escape empties the field, and leaves it once it is empty; Return asks the servers at once, and
//! goes to the results, opening the first unless one is chosen, so ↑ and ↓ move through them.

use ore_core::Scope;
use ore_core::selection::Event;
use ore_ui::{Scheme, icons, space};
use rune::{El, Key, KeyEvent, Tx, col, row};
use rune_kit::{Kit, SegmentedControl, TextInput};

use crate::{MessageListHost, Within, end_search, rows, search_within, servers, typed};

/// The field's height: a capsule a finger's width tall, on the 8 pt grid (with its half step).
const HEIGHT: f32 = 4.5 * space::GRID;

pub(crate) fn view<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let edit = &host.message_list().field;
    let mut input = TextInput::new(edit)
        .placeholder("Search mail")
        .label("Search mail")
        .leading_icon(&icons::SEARCH)
        .spellcheck(false)
        .width(None)
        .height(HEIGHT);
    if !edit.text.is_empty() {
        input = input.clear_button().clear_button_label("Clear Search").on_action(|host: &mut H, _| end_search(host));
    }
    let field = input
        .on_edit(|host: &mut H| &mut host.message_list_mut().field)
        .on_change(|host: &mut H, tx: &mut Tx| typed(host, tx.clock()))
        .on_key(key::<H>)
        .on_submit(submit::<H>)
        .build(k)
        .key("message-search");

    let mut bar =
        col().key("message-search-bar").w_full().px(space::SM + space::XS).pb(space::SM).gap(space::SM).child(field);
    if let Some(choice) = within_choice(host, k) {
        bar = bar.child(choice);
    }
    bar
}

/// All Mail, or only the open scope: while a search is on, outside All Mail itself.
fn within_choice<H: MessageListHost>(host: &H, k: &Kit) -> Option<El> {
    let list = host.message_list();
    let scope = host.scope();
    if list.search.query().is_none() || scope == Scope::AllMail {
        return None;
    }
    let labels = ["All Mail", host.store().title(scope)];
    let selected = match list.within {
        Within::AllMail => 0,
        Within::Scope => 1,
    };
    let choice = SegmentedControl::new(&labels, Some(selected))
        .label("Search in")
        .fit()
        .on_pick(|host: &mut H, picked, _| {
            search_within(host, if picked == 0 { Within::AllMail } else { Within::Scope });
        })
        .build(k)
        .key("message-search-within");
    Some(row().w_full().child(choice))
}

/// Escape empties the field, or, empty, leaves it.
fn key<H: MessageListHost>(host: &mut H, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Escape || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.shift {
        return false;
    }
    if host.message_list().field.text.is_empty() {
        tx.blur();
    } else {
        end_search(host);
    }
    true
}

/// Return asks the servers at once, and goes to the results: the first opens, unless one of them
/// is chosen, and keys move through them from there. While the results are still coming, it only
/// leaves the field.
fn submit<H: MessageListHost>(host: &mut H, tx: &mut Tx) {
    tx.blur();
    servers::ask_now(host);
    let list = host.message_list();
    if list.search.shown().is_none() || list.search.is_finding() {
        return;
    }
    let ids = rows(host);
    let chosen = host.selection().messages().any(|message| ids.contains(&message));
    if !chosen && let Some(&first) = ids.first() {
        host.choose(Event::Choose(first));
    }
}
