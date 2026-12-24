//! Who comes, as the editor shows it: each guest, optional or not and taken off the list where
//! the person may, and a field to invite more by address, which suggests people as a name is
//! typed ([`suggestions`](super::suggestions)). Addresses typed join the event when the person
//! presses Return in the field, or saves; one that isn't an address says so under the field, and
//! the event waits. Under them, Find a Time ([`find_time`]), which lays their days side by side,
//! and what the guests may do, where the person may say (Google Calendar's guest permissions).

use ore_calendar::event::{Attendee, GuestPermissions};
use ore_ui::widgets::avatar;
use ore_ui::{icons, space};
use rune::{AutoComplete, El, Tx, col, row, text};
use rune_kit::{Checkbox, IconButton, IconButtonVariant, Kit, State, TextInput};

use super::sections::{Sections, paste, section as titled, take};
use super::{Editor, Field, KEY, edit, find_time, suggestions};
use crate::CalendarHost;
use crate::actions::address;
use crate::details::words;

/// The key of the field guests are typed in, which the people suggested hang from.
pub(super) fn field_key() -> String {
    format!("{KEY}-guests-field")
}

/// The key of that field with what it says is wrong under it.
fn typed_key() -> String {
    format!("{KEY}-guests-typed")
}

/// Takes the person to the field guests are typed in and what it says is wrong with them under it,
/// wherever the editor is scrolled.
pub(super) fn show_field(tx: &mut Tx) {
    tx.focus(field_key(), false);
    tx.scroll_into_view(typed_key());
}

/// The section, while the event has guests or the person may invite some; the people suggested
/// for the guest being typed are laid over the window in `layer`.
pub(super) fn section<H: CalendarHost>(sections: &Sections<H>, layer: &mut Vec<El>) -> Option<El> {
    let k = sections.kit();
    let editor = sections.editor;
    let draft = &editor.draft;
    let takes = draft.takes_guests(sections.host.calendars());
    let guests: Vec<&Attendee> = draft.guests().collect();
    if guests.is_empty() && !takes {
        return None;
    }
    let manages = sections.permissions().manage_guests;
    let mut parts: Vec<El> = guests.iter().map(|guest| row_of::<H>(sections, guest, manages)).collect();
    if takes {
        let field = TextInput::new(editor.fields.edit(Field::Guests))
            .width(None)
            .label("Add guests")
            .placeholder("Add guests by email")
            .spellcheck(false)
            .reveal_caret_on_focus(true)
            .invalid(editor.guest_error.is_some())
            .auto_complete(AutoComplete::List)
            .active_descendant(suggestions::active_row(editor))
            .on_edit(|host: &mut H| host.calendar_half_mut().editor.fields_mut().edit_mut(Field::Guests))
            .on_change(|host: &mut H, _: &mut Tx| take(host, Field::Guests))
            .on_input_paste(|host: &mut H, content, _: &mut Tx| paste(host, Field::Guests, content.text()))
            .on_key(suggestions::key::<H>)
            .on_submit(|host: &mut H, tx: &mut Tx| {
                edit(host, add_typed);
                show_field(tx);
            })
            .build(k)
            .key(field_key());
        let error = editor.guest_error.as_ref().map(|error| {
            let says = text(error.to_string()).font(k.ty.caption()).color(k.c.warning.fg).wrap_anywhere();
            says.key(format!("{KEY}-guests-error"))
        });
        parts.push(col().key(typed_key()).w_full().gap(space::SM).child(field).children(error));
        suggestions::view::<H>(k, editor, layer);
    }
    if find_time::account_to_ask(editor, sections.host).is_some() {
        parts.push(find_time::button::<H>(k));
    }
    if sections.permissions().change_guest_permissions {
        parts.push(permissions::<H>(k, draft.event().guest_permissions));
    }
    Some(titled(k, "Guests", "guests", parts))
}

/// A guest: their initials and name, their address under the pointer, then, where the person may,
/// whether they may skip it and the button that takes them off the list.
fn row_of<H: CalendarHost>(sections: &Sections<H>, guest: &Attendee, manages: bool) -> El {
    let k = sections.kit();
    let email = guest.email.clone();
    let name = guest.display_name().to_owned();
    let mut line = row()
        .key(format!("{KEY}-guest-{email}"))
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(avatar(k, &address(guest).initials()))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .help(words::who(guest))
                .child(text(name.clone()).font(k.ty.ui).color(k.c.text_base).truncate()),
        );
    if manages {
        let optional = guest.optional;
        let toggled = email.clone();
        let checkbox = Checkbox::new(optional)
            .label("Optional")
            .on_toggle(move |host: &mut H| {
                let email = toggled.clone();
                super::change(host, move |draft, _| draft.set_optional(&email, !optional));
            })
            .build(k)
            .key(format!("{KEY}-optional-{email}"));
        let remove = IconButton::new(&icons::CLOSE)
            .variant(IconButtonVariant::GhostMuted)
            .label(format!("Remove {name}"))
            .help(format!("Remove {name}"))
            .on_press(move |host: &mut H| {
                let email = email.clone();
                super::change(host, move |draft, _| draft.remove_guest(&email));
            })
            .build(k)
            .key(format!("{KEY}-remove-{}", guest.email));
        line = line.child(checkbox).child(remove);
    }
    line
}

/// What the guests may do, as `allowed` says: change the event, invite others, see who else comes.
/// Who may change it may do both others, so those stay ticked, and can't be unticked, while they
/// may.
fn permissions<H: CalendarHost>(k: &Kit, allowed: GuestPermissions) -> El {
    let choice =
        |label: &str, name: &str, on: bool, held: bool, allow: fn(GuestPermissions, bool) -> GuestPermissions| {
            let checkbox = Checkbox::new(on).label(label).on_toggle(move |host: &mut H| {
                super::change(host, move |draft, _| {
                    let permissions = allow(draft.event().guest_permissions, !on);
                    draft.set_guest_permissions(permissions);
                });
            });
            let checkbox = if held { checkbox.state(State::Disabled) } else { checkbox };
            checkbox.build(k).key(format!("{KEY}-guests-can-{name}"))
        };
    let held = allowed.can_modify;
    col()
        .key(format!("{KEY}-guest-permissions"))
        .w_full()
        .gap(space::XS)
        .child(text("Guests can").font(k.ty.caption()).color(k.c.text_muted))
        .child(choice("Modify event", "modify", allowed.can_modify, false, |p, on| GuestPermissions {
            can_modify: on,
            ..p
        }))
        .child(choice("Invite others", "invite", allowed.can_invite_others, held, |p, on| GuestPermissions {
            can_invite_others: on,
            ..p
        }))
        .child(choice("See guest list", "see", allowed.can_see_other_guests, held, |p, on| GuestPermissions {
            can_see_other_guests: on,
            ..p
        }))
}

/// Types `typed` in the open editor's guests field, after what it holds, and suggests people for
/// the guest being typed, as a person who went there from the title and typed it does.
pub(crate) fn type_guests<H: CalendarHost>(host: &mut H, typed: &str) {
    edit(host, |editor, _| {
        editor.fields.edit_mut(Field::Title).focused = false;
        editor.fields.edit_mut(Field::Guests).focused = true;
        let text = format!("{}{typed}", editor.fields.edit(Field::Guests).text);
        super::show(editor.fields.edit_mut(Field::Guests), &text);
        editor.guest_error = None;
    });
    suggestions::suggest(host);
}

/// Invites the guests typed in the editor's field, which empties; or says why one isn't an
/// address, and leaves the field as it is. Nothing is typed where the editor takes no guests.
pub(super) fn add_typed<H: CalendarHost>(editor: &mut Editor, host: &H) {
    let store = host.calendars();
    let typed = editor.fields.edit(Field::Guests).text.clone();
    if typed.trim().is_empty() || !editor.draft.takes_guests(store) {
        return;
    }
    let zone = host.calendar_half().zone().clone();
    let mut invited = Ok(());
    editor.change(&zone, |draft| invited = draft.invite(&typed, store, &mut || host.random()));
    match invited {
        Ok(()) => {
            super::show(editor.fields.edit_mut(Field::Guests), "");
            editor.guest_error = None;
        }
        Err(error) => editor.guest_error = Some(error),
    }
}
