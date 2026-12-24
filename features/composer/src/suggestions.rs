//! The people an address field suggests as a name or an address is typed in To, Cc or Bcc, as
//! Gmail's do: whom the person exchanges mail with ([`ComposerHost::people_matching`]), never
//! anyone the message already goes to. The list hangs under the field, which keeps the keyboard:
//! the arrows move its highlight, Return or Tab puts the one highlighted in place of what was
//! typed, Escape sends it away.

use ore_core::{Address, Draft, Typed, parse_typed, same_email, typing_entry};
use ore_ui::space;
use ore_ui::suggestions::{self, ListKey, Suggestions};
use rune::{El, KeyEvent, Tx};
use rune_kit::{Kit, Placement, PopupList};

use crate::dock::ComposerId;
use crate::fields::key;
use crate::writing::{Field, Writing};
use crate::{ComposerHost, recipients};

/// The most people suggested at once.
const SUGGESTED: usize = 8;
/// How wide the list is: room for a name and an address beside it.
const WIDTH: f32 = 40.0 * space::GRID;

/// Whom an address field suggests for the entry being typed in it: until the person chooses one,
/// or sends the list away until the next keystroke.
#[derive(Clone, Debug)]
pub(crate) struct Suggesting {
    pub(crate) field: Field,
    people: Suggestions<Address>,
}

/// Suggests people for the entry being typed in composer `id`'s `field`, as it now reads; or none,
/// once nothing is being typed there.
pub(crate) fn suggest<H: ComposerHost>(host: &mut H, id: ComposerId, field: Field) {
    let Some(writing) = host.dock().writing(id) else { return };
    let people = typing_entry(recipients::typing(writing.edit(field))).and_then(|typing| {
        // Asked for more than shown, as some may be on the message already.
        let found = host.people_matching(typing, SUGGESTED + recipients(&writing.draft).len());
        let unlisted = found.into_iter().filter(|person| !goes_to(&writing.draft, &person.email));
        Suggestions::of(unlisted.take(SUGGESTED).collect())
    });
    if let Some(writing) = host.dock_mut().writing_mut(id) {
        writing.suggesting = people.map(|people| Suggesting { field, people });
    }
}

/// An address field's keys while it suggests people. Tab puts the one highlighted in, as Return
/// does.
pub(crate) fn on_key<H: ComposerHost>(host: &mut H, id: ComposerId, field: Field, ev: &KeyEvent, now: f64) -> bool {
    let Some(writing) = host.dock_mut().writing_mut(id) else { return false };
    let Some(key) = ListKey::of(writing.edit(field), ev) else { return false };
    let Some(suggesting) = writing.suggesting.as_mut().filter(|suggesting| suggesting.field == field) else {
        return false;
    };
    match key {
        ListKey::Move { forward } => suggesting.people.step(forward),
        ListKey::Choose | ListKey::Tab { back: false } => {
            let email = suggesting.people.active().email.clone();
            choose(host, id, &email, now);
        }
        ListKey::Dismiss => writing.suggesting = None,
        ListKey::Tab { back: true } => return false,
    }
    true
}

/// Puts the person suggested at `email` in place of the entry being typed, after the entries
/// typed before it and a separator for the next, and sends the list away.
fn choose<H: ComposerHost>(host: &mut H, id: ComposerId, email: &str, now: f64) {
    let Some(writing) = host.dock_mut().writing_mut(id) else { return };
    let Some(Suggesting { field, people }) = writing.suggesting.take() else { return };
    let Some(person) = people.found().iter().find(|person| person.email == email) else { return };
    recipients::choose(writing.edit_mut(field), person);
    writing.typed(field, now);
}

/// The key of the list; each person's row is keyed by their address under it.
pub(crate) fn list_key(id: ComposerId) -> String {
    id.key("suggestions")
}

/// The row of the person highlighted for `field`, which a screen reader reads from the field.
pub(crate) fn active_row(id: ComposerId, writing: &Writing, field: Field) -> Option<String> {
    let suggesting = writing.suggesting.as_ref().filter(|suggesting| suggesting.field == field)?;
    Some(suggestions::row_key(&list_key(id), &suggesting.people.active().email))
}

/// The list under the field it suggests for, while it suggests anyone.
pub(crate) fn view<H: ComposerHost>(id: ComposerId, writing: &Writing, k: &Kit, layer: &mut Vec<El>) {
    let Some(Suggesting { field, people }) = &writing.suggesting else { return };
    PopupList::new(list_key(id), id.key(key(*field)))
        .placement(Placement::BottomStart)
        .gutter(space::XS)
        .width(WIDTH)
        .label("Suggested recipients")
        .items(people.found().iter().map(|person| suggestions::person(&person.name, &person.email)))
        .active(Some(people.active_at()))
        .on_active(move |host: &mut H, row| {
            if let Some(suggesting) = host.dock_mut().writing_mut(id).and_then(|writing| writing.suggesting.as_mut()) {
                suggesting.people.highlight(row);
            }
        })
        .on_choose(move |host: &mut H, email: &str, tx: &mut Tx| choose(host, id, email, tx.clock()))
        .on_close(move |host: &mut H| {
            if let Some(writing) = host.dock_mut().writing_mut(id) {
                writing.suggesting = None;
            }
        })
        .non_blocking_dismiss(true)
        .build(k, layer);
}

/// Every address `draft` goes to, as typed in To, Cc and Bcc.
fn recipients(draft: &Draft) -> Vec<String> {
    [&draft.to, &draft.cc, &draft.bcc]
        .into_iter()
        .flat_map(|field| parse_typed(field))
        .flat_map(|entry| match entry {
            Typed::Address(address) if !address.name.is_empty() => vec![address.email],
            Typed::Address(Address { email: text, .. }) | Typed::Unreadable(text) => {
                text.split_whitespace().map(str::to_owned).collect()
            }
        })
        .collect()
}

/// Whether `draft` goes to `email` already.
fn goes_to(draft: &Draft, email: &str) -> bool {
    recipients(draft).iter().any(|recipient| same_email(recipient, email))
}

#[cfg(test)]
mod tests;
