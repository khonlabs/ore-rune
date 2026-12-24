//! The people the guests field suggests as a guest is typed: whom the person meets on events, then
//! whom they exchange mail with ([`CalendarHost::people_matching`]), never anyone already on the
//! event. The list hangs under the field, which keeps the keyboard: the arrows move its highlight,
//! Return invites the one highlighted, Escape sends it away. Choosing someone invites them at
//! once, under their name, with any guests typed before them.

use ore_core::{Address, choosing_entry, typing_entry};
use ore_ui::space;
use rune::{El, Key, KeyEvent, Tx};
use rune_kit::{Kit, Placement, PopupItem, PopupList};

use super::guests::{add_typed, field_key};
use super::{Editing, Editor, Field, KEY, WIDTH, edit};
use crate::CalendarHost;

/// The most people suggested at once.
const SUGGESTED: usize = 8;

/// The list's key; each person's row is keyed by their address under it.
pub(super) fn list_key() -> String {
    format!("{KEY}-guest-suggestions")
}

/// Whom the guests field suggests for the guest being typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Suggesting {
    /// No list: nothing typed to suggest for, no one found, or the list sent away until the next
    /// keystroke.
    #[default]
    Hidden,
    /// `people`, never none, could be the guest being typed; Return invites the one at `active`.
    Shown { people: Vec<Address>, active: usize },
}

impl Suggesting {
    /// A list of `people`, the first highlighted; none when there is no one.
    fn of(people: Vec<Address>) -> Self {
        match people.is_empty() {
            true => Self::Hidden,
            false => Self::Shown { people, active: 0 },
        }
    }

    /// The person highlighted.
    fn active(&self) -> Option<&Address> {
        match self {
            Self::Hidden => None,
            Self::Shown { people, active } => people.get(*active),
        }
    }

    /// The person suggested at `email`.
    fn person(&self, email: &str) -> Option<&Address> {
        match self {
            Self::Hidden => None,
            Self::Shown { people, .. } => people.iter().find(|person| person.email == email),
        }
    }

    /// Highlights the next person, or the previous one; past either end, round to the other.
    fn step(&mut self, forward: bool) {
        if let Self::Shown { people, active } = self {
            let count = people.len();
            *active = if forward { (*active + 1) % count } else { (*active + count - 1) % count };
        }
    }

    /// Highlights the person at `email`.
    fn highlight(&mut self, email: &str) {
        if let Self::Shown { people, active } = self
            && let Some(at) = people.iter().position(|person| person.email == email)
        {
            *active = at;
        }
    }
}

/// Suggests people for the guest being typed in the open editor, as its field now reads; or none,
/// once nothing is being typed.
pub(super) fn suggest<H: CalendarHost>(host: &mut H) {
    edit(host, |editor, host| {
        editor.suggesting = match typing_entry(&editor.fields.edit(Field::Guests).text) {
            Some(typing) => {
                // Asked for more than shown, as some may be on the event already.
                let found = host.people_matching(typing, SUGGESTED + editor.draft.event().attendees.len());
                let unlisted = found.into_iter().filter(|person| !editor.draft.lists(&person.email));
                Suggesting::of(unlisted.take(SUGGESTED).collect())
            }
            None => Suggesting::Hidden,
        };
    });
}

/// The guests field's keys while people are suggested: the arrows move the highlight, Return
/// invites the one highlighted, Escape sends the list away, and Tab leaves the field with it gone.
/// The rest are the field's, as are all while a word is still being composed.
pub(super) fn key<H: CalendarHost>(host: &mut H, ev: &KeyEvent, _: &mut Tx) -> bool {
    let Editing::Open(editor) = &host.calendar_half().editor.editing else { return false };
    let suggesting = editor.suggesting != Suggesting::Hidden && editor.fields.edit(Field::Guests).preedit().is_none();
    if !suggesting || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        return false;
    }
    match ev.key {
        Key::Down | Key::Up if !ev.mods.shift => edit(host, |editor, _| editor.suggesting.step(ev.key == Key::Down)),
        Key::Enter if !ev.mods.shift => {
            if let Some(email) = editor.suggesting.active().map(|person| person.email.clone()) {
                choose(host, &email);
            }
        }
        Key::Escape => hide(host),
        Key::Tab => {
            hide(host);
            return false;
        }
        _ => return false,
    }
    true
}

/// Invites the person suggested at `email` in place of the guest being typed, with the guests
/// typed before them, as Return in the field would.
fn choose<H: CalendarHost>(host: &mut H, email: &str) {
    edit(host, |editor, host| {
        let Some(person) = editor.suggesting.person(email) else { return };
        let typed = choosing_entry(&editor.fields.edit(Field::Guests).text, person);
        super::show(editor.fields.edit_mut(Field::Guests), &typed);
        editor.suggesting = Suggesting::Hidden;
        add_typed(editor, host);
    });
}

fn hide<H: CalendarHost>(host: &mut H) {
    edit(host, |editor, _| editor.suggesting = Suggesting::Hidden);
}

/// The row of the person highlighted, which a screen reader reads from the field.
pub(super) fn active_row(editor: &Editor) -> Option<String> {
    editor.suggesting.active().map(|person| format!("{}-option-{}", list_key(), person.email))
}

/// The list under the guests field, while it suggests anyone: each person by the name they go by,
/// with their address beside it.
pub(super) fn view<H: CalendarHost>(k: &Kit, editor: &Editor, layer: &mut Vec<El>) {
    let Suggesting::Shown { people, active } = &editor.suggesting else { return };
    let emails: Vec<String> = people.iter().map(|person| person.email.clone()).collect();
    let rows = people.iter().map(|person| match person.name.trim() {
        "" => PopupItem::new(&person.email, &person.email),
        name => PopupItem::new(&person.email, name).description(&person.email),
    });
    PopupList::new(list_key(), field_key())
        .placement(Placement::BottomStart)
        .gutter(space::XS)
        // As wide as the field it hangs from, which spans the editor's fields.
        .width(WIDTH - 2.0 * space::MD)
        .label("Suggested guests")
        .items(rows)
        .active(Some(*active))
        .on_active(move |host: &mut H, row| {
            if let Some(email) = emails.get(row) {
                edit(host, |editor, _| editor.suggesting.highlight(email));
            }
        })
        .on_choose(|host: &mut H, email: &str, _: &mut Tx| choose(host, email))
        .on_close(hide::<H>)
        .non_blocking_dismiss(true)
        .build(k, layer);
}

#[cfg(test)]
mod tests;
