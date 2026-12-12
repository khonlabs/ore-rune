//! The people an address field suggests as a name or an address is typed in To, Cc or Bcc, as
//! Gmail's do: whom the person exchanges mail with ([`ComposerHost::people_matching`]), never
//! anyone the message already goes to. The list hangs under the field, which keeps the keyboard:
//! the arrows move its highlight, Return or Tab puts the one highlighted in place of what was
//! typed, Escape sends it away.

use ore_core::{Address, Draft, Typed, choosing_entry, parse_typed, same_email, typing_entry};
use ore_ui::space;
use rune::{El, Key, KeyEvent, Tx};
use rune_kit::{Kit, Placement, PopupItem, PopupList};

use crate::ComposerHost;
use crate::dock::ComposerId;
use crate::fields::key;
use crate::writing::{Field, Writing};

/// The most people suggested at once.
const SUGGESTED: usize = 8;
/// How wide the list is: room for a name and an address beside it.
const WIDTH: f32 = 40.0 * space::GRID;

/// Whom an address field suggests for the entry being typed in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Suggesting {
    /// No list: nothing typed to suggest for, no one found, or the list sent away until the next
    /// keystroke.
    #[default]
    Hidden,
    /// `people`, never none, could be the entry being typed in `field`; Return puts in the one at
    /// `active`.
    Shown { field: Field, people: Vec<Address>, active: usize },
}

impl Suggesting {
    /// A list of `people` for `field`, the first highlighted; none when there is no one.
    fn of(field: Field, people: Vec<Address>) -> Self {
        match people.is_empty() {
            true => Self::Hidden,
            false => Self::Shown { field, people, active: 0 },
        }
    }

    /// The field it suggests for, and the person highlighted.
    fn active(&self) -> Option<(Field, &Address)> {
        match self {
            Self::Hidden => None,
            Self::Shown { field, people, active } => people.get(*active).map(|person| (*field, person)),
        }
    }

    /// Highlights the next person, or the previous one; past either end, round to the other.
    fn step(&mut self, forward: bool) {
        if let Self::Shown { people, active, .. } = self {
            let count = people.len();
            *active = if forward { (*active + 1) % count } else { (*active + count - 1) % count };
        }
    }

    /// Highlights the person at `email`.
    fn highlight(&mut self, email: &str) {
        if let Self::Shown { people, active, .. } = self
            && let Some(at) = people.iter().position(|person| person.email == email)
        {
            *active = at;
        }
    }

    /// Whether it lists people for `field`.
    fn shows(&self, field: Field) -> bool {
        matches!(self, Self::Shown { field: shown, .. } if *shown == field)
    }
}

/// Whether `field` takes addresses, and so suggests people.
pub(crate) fn takes_people(field: Field) -> bool {
    matches!(field, Field::To | Field::Cc | Field::Bcc)
}

/// Suggests people for the entry being typed in composer `id`'s `field`, as it now reads; or none,
/// once nothing is being typed there.
pub(crate) fn suggest<H: ComposerHost>(host: &mut H, id: ComposerId, field: Field) {
    let Some(writing) = host.dock().writing(id) else { return };
    let suggesting = match typing_entry(&writing.edit(field).text) {
        // Asked for more than shown, as some may be on the message already.
        Some(typing) => {
            let found = host.people_matching(typing, SUGGESTED + recipients(&writing.draft).len());
            let unlisted = found.into_iter().filter(|person| !goes_to(&writing.draft, &person.email));
            Suggesting::of(field, unlisted.take(SUGGESTED).collect())
        }
        None => Suggesting::Hidden,
    };
    if let Some(writing) = host.dock_mut().writing_mut(id) {
        writing.suggesting = suggesting;
    }
}

/// An address field's keys while it suggests people: the arrows move the highlight, Return and
/// Tab put the one highlighted in, Escape sends the list away. The rest are the field's, as are
/// all while a word is still being composed.
pub(crate) fn on_key<H: ComposerHost>(host: &mut H, id: ComposerId, field: Field, ev: &KeyEvent, now: f64) -> bool {
    let Some(writing) = host.dock().writing(id) else { return false };
    let suggesting = writing.suggesting.shows(field) && writing.edit(field).preedit().is_none();
    if !suggesting || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        return false;
    }
    match ev.key {
        Key::Down | Key::Up if !ev.mods.shift => change(host, id, |s| s.step(ev.key == Key::Down)),
        Key::Enter | Key::Tab if !ev.mods.shift => {
            let Some(email) = writing.suggesting.active().map(|(_, person)| person.email.clone()) else {
                return false;
            };
            choose(host, id, &email, now);
        }
        Key::Escape => hide(host, id),
        _ => return false,
    }
    true
}

/// Puts the person suggested at `email` in place of the entry being typed, after the entries
/// typed before it and a separator for the next, and sends the list away.
fn choose<H: ComposerHost>(host: &mut H, id: ComposerId, email: &str, now: f64) {
    let Some(writing) = host.dock_mut().writing_mut(id) else { return };
    let Suggesting::Shown { field, people, .. } = std::mem::take(&mut writing.suggesting) else { return };
    let Some(person) = people.iter().find(|person| person.email == email) else { return };
    let chosen = format!("{}, ", choosing_entry(&writing.edit(field).text, person));
    let edit = writing.edit_mut(field);
    let end = edit.text.len();
    edit.set_selection(0, end);
    edit.insert(&chosen);
    writing.typed(field, now);
}

fn hide<H: ComposerHost>(host: &mut H, id: ComposerId) {
    change(host, id, |suggesting| *suggesting = Suggesting::Hidden);
}

fn change<H: ComposerHost>(host: &mut H, id: ComposerId, f: impl FnOnce(&mut Suggesting)) {
    if let Some(writing) = host.dock_mut().writing_mut(id) {
        f(&mut writing.suggesting);
    }
}

/// The key of the list; each person's row is keyed by their address under it.
pub(crate) fn list_key(id: ComposerId) -> String {
    id.key("suggestions")
}

/// The row of the person highlighted for `field`, which a screen reader reads from the field.
pub(crate) fn active_row(id: ComposerId, writing: &Writing, field: Field) -> Option<String> {
    let (shown, person) = writing.suggesting.active()?;
    (shown == field).then(|| format!("{}-option-{}", list_key(id), person.email))
}

/// The list under the field it suggests for, while it suggests anyone: each person by the name they
/// go by, with their address beside it.
pub(crate) fn view<H: ComposerHost>(id: ComposerId, writing: &Writing, k: &Kit, layer: &mut Vec<El>) {
    let Suggesting::Shown { field, people, active } = &writing.suggesting else { return };
    let emails: Vec<String> = people.iter().map(|person| person.email.clone()).collect();
    let rows = people.iter().map(|person| match person.name.trim() {
        "" => PopupItem::new(&person.email, &person.email),
        name => PopupItem::new(&person.email, name).description(&person.email),
    });
    PopupList::new(list_key(id), id.key(key(*field)))
        .placement(Placement::BottomStart)
        .gutter(space::XS)
        .width(WIDTH)
        .label("Suggested recipients")
        .items(rows)
        .active(Some(*active))
        .on_active(move |host: &mut H, row| {
            if let Some(email) = emails.get(row) {
                change(host, id, |suggesting| suggesting.highlight(email));
            }
        })
        .on_choose(move |host: &mut H, email: &str, tx: &mut Tx| choose(host, id, email, tx.clock()))
        .on_close(move |host: &mut H| hide(host, id))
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
