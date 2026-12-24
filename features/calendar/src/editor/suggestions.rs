//! The people the guests field suggests as a guest is typed: whom the person meets on events, then
//! whom they exchange mail with ([`CalendarHost::people_matching`]), never anyone already on the
//! event. The list hangs under the field, which keeps the keyboard: the arrows move its highlight,
//! Return invites the one highlighted, Escape sends it away. Choosing someone invites them at
//! once, under their name, with any guests typed before them.

use ore_core::{choosing_entry, typing_entry};
use ore_ui::space;
use ore_ui::suggestions::{self, ListKey, Suggestions};
use rune::{El, KeyEvent, Tx};
use rune_kit::{Kit, Placement, PopupList};

use super::guests::{add_typed, field_key};
use super::{Editing, Editor, Field, KEY, WIDTH, edit};
use crate::CalendarHost;

/// The most people suggested at once.
const SUGGESTED: usize = 8;

/// The list's key; each person's row is keyed by their address under it.
pub(super) fn list_key() -> String {
    format!("{KEY}-guest-suggestions")
}

/// Suggests people for the guest being typed in the open editor, as its field now reads; or none,
/// once nothing is being typed.
pub(super) fn suggest<H: CalendarHost>(host: &mut H) {
    edit(host, |editor, host| {
        editor.suggesting = typing_entry(&editor.fields.edit(Field::Guests).text).and_then(|typing| {
            // Asked for more than shown, as some may be on the event already.
            let found = host.people_matching(typing, SUGGESTED + editor.draft.event().attendees.len());
            let unlisted = found.into_iter().filter(|person| !editor.draft.lists(&person.email));
            Suggestions::of(unlisted.take(SUGGESTED).collect())
        });
    });
}

/// The guests field's keys while people are suggested. Return invites the one highlighted, and Tab
/// leaves the field with the list gone.
pub(super) fn key<H: CalendarHost>(host: &mut H, ev: &KeyEvent, _: &mut Tx) -> bool {
    let Editing::Open(editor) = &mut host.calendar_half_mut().editor.editing else { return false };
    let Some(key) = ListKey::of(editor.fields.edit(Field::Guests), ev) else { return false };
    let Some(people) = &mut editor.suggesting else { return false };
    match key {
        ListKey::Move { forward } => people.step(forward),
        ListKey::Choose => {
            let email = people.active().email.clone();
            choose(host, &email);
        }
        ListKey::Dismiss => editor.suggesting = None,
        ListKey::Tab { .. } => {
            editor.suggesting = None;
            return false;
        }
    }
    true
}

/// Invites the person suggested at `email` in place of the guest being typed, with the guests
/// typed before them, as Return in the field would.
fn choose<H: CalendarHost>(host: &mut H, email: &str) {
    edit(host, |editor, host| {
        let Some(people) = editor.suggesting.take() else { return };
        let Some(person) = people.found().iter().find(|person| person.email == email) else { return };
        let typed = choosing_entry(&editor.fields.edit(Field::Guests).text, person);
        super::show(editor.fields.edit_mut(Field::Guests), &typed);
        add_typed(editor, host);
    });
}

/// The row of the person highlighted, which a screen reader reads from the field.
pub(super) fn active_row(editor: &Editor) -> Option<String> {
    editor.suggesting.as_ref().map(|people| suggestions::row_key(&list_key(), &people.active().email))
}

/// The list under the guests field, while it suggests anyone.
pub(super) fn view<H: CalendarHost>(k: &Kit, editor: &Editor, layer: &mut Vec<El>) {
    let Some(people) = &editor.suggesting else { return };
    PopupList::new(list_key(), field_key())
        .placement(Placement::BottomStart)
        .gutter(space::XS)
        // As wide as the field it hangs from, which spans the editor's fields.
        .width(WIDTH - 2.0 * space::MD)
        .label("Suggested guests")
        .items(people.found().iter().map(|person| suggestions::person(&person.name, &person.email)))
        .active(Some(people.active_at()))
        .on_active(|host: &mut H, row| {
            edit(host, |editor, _| {
                if let Some(people) = &mut editor.suggesting {
                    people.highlight(row);
                }
            });
        })
        .on_choose(|host: &mut H, email: &str, _: &mut Tx| choose(host, email))
        .on_close(|host: &mut H| edit(host, |editor, _| editor.suggesting = None))
        .non_blocking_dismiss(true)
        .build(k, layer);
}

#[cfg(test)]
mod tests;
