//! A composer's fields: From while there is a choice or it can't be sent from, To with the Bcc
//! button, Cc, Bcc while it shows, and Subject, each a quiet label beside its field over a hairline;
//! then the message. The address fields suggest people as they are typed in ([`suggestions`]).

use ore_core::{Account, AccountId, Address, Draft, ends_line, joined_lines};
use ore_ui::suggestions::ListKey;
use ore_ui::widgets::writing_area;
use ore_ui::{Scheme, space};
use rune::{
    AutoComplete, ClipboardContent, El, InputCause, InputPress, Key, KeyEvent, TextEdit, Tx, col, el, row, text,
};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Select, SelectOption, State, TextAreaMetrics, TextInput};

use crate::asking::{Asking, InMenu, ask, stop_asking};
use crate::dock::ComposerId;
use crate::files::Place;
use crate::writing::{Field, Writing};
use crate::{ComposerHost, dropping, link, picked, pictures, recipients, suggestions};

/// The labels' column, wide enough for "Subject".
const LABEL_WIDTH: f32 = 7.0 * space::GRID;
/// A row's least height: a regular control's, on the 8 pt grid.
const ROW_HEIGHT: f32 = 5.0 * space::GRID;
/// What To shows while it is empty.
const EXAMPLE: &str = "name@example.com";

/// The rows above the message: who it goes to ([`recipients`]), then Subject.
pub(crate) fn header<H: ComposerHost>(
    host: &H,
    id: ComposerId,
    writing: &Writing,
    scheme: &Scheme,
    layer: &mut Vec<El>,
) -> El {
    let k = &scheme.kit;
    let subject = labelled(k, "Subject", field::<H>(id, writing, Field::Subject, k));
    recipients(host, id, writing, scheme, layer).child(subject)
}

/// Who the message goes to, by their names as To, Cc and Bcc hold them, for a line that stands
/// for those rows: none while it goes to no one yet.
pub(crate) fn names(writing: &Writing) -> Option<String> {
    let draft = &writing.draft;
    let names: Vec<String> = [&draft.to, &draft.cc, &draft.bcc]
        .into_iter()
        .flat_map(|field| Draft::addresses(field))
        .map(|address| recipients::label(&address))
        .collect();
    (!names.is_empty()).then(|| names.join(", "))
}

/// The rows of who the message goes to: From while there is a choice or it can't be sent from, To with the Bcc button, Cc,
/// and Bcc while it shows.
pub(crate) fn recipients<H: ComposerHost>(
    host: &H,
    id: ComposerId,
    writing: &Writing,
    scheme: &Scheme,
    layer: &mut Vec<El>,
) -> El {
    let k = &scheme.kit;
    let mut rows = col().key(id.key("fields")).w_full().px(space::MD);
    if let Some(from) = from(host, id, writing, k, layer) {
        rows = rows.child(labelled(k, "From", from));
    }
    let to = row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(field::<H>(id, writing, Field::To, k).grow(1.0).min_w(0.0))
        .child(bcc_button::<H>(id, writing, k));
    rows = rows.child(labelled(k, "To", to)).child(labelled(k, "Cc", field::<H>(id, writing, Field::Cc, k)));
    if writing.shows_bcc() {
        rows = rows.child(labelled(k, "Bcc", field::<H>(id, writing, Field::Bcc, k)));
    }
    suggestions::view::<H>(id, writing, k, layer);
    rows
}

/// The message itself, growing with what is written in it. A word longer than a line, a link
/// pasted in say, breaks to fit rather than running out of sight past the composer's edge. The
/// pictures set in it show as they will go, once the host has them ready; until then, by name.
/// Files dropped or pasted on it are set in it where they are pictures, as in Gmail, and attached
/// otherwise; so is a picture pasted on its own. It is `rows` lines tall at the least.
pub(crate) fn body<H: ComposerHost>(host: &H, id: ComposerId, writing: &Writing, rows: usize, scheme: &Scheme) -> El {
    let shown = pictures::shown(host, id, writing, scheme);
    let padding = scheme.kit.metrics.text_area.unwrap_or_else(|| TextAreaMetrics::kit(&scheme.kit)).padding;
    // It takes no typing while the assistant works on it.
    let body = writing_area(writing.edit(Field::Body))
        .pill_inline_image(move |pill| shown.get(pill).cloned())
        .read_only(writing.assist.is_working())
        .plain()
        .width(None)
        .wrap_anywhere()
        .rows(rows)
        .label(Field::Body.name())
        .reveal_caret_on_focus(!writing.comes_up)
        .on_edit_opt(move |host: &mut H| host.dock_mut().edit_mut(id, Field::Body))
        .on_change(move |host: &mut H, tx: &mut Tx| typed(host, id, Field::Body, tx))
        .on_focus_change(move |host: &mut H, focused, tx: &mut Tx| {
            entered(host, id, Field::Body, focused, tx.clock());
        })
        .on_key(move |host: &mut H, ev: &KeyEvent, _: &mut Tx| {
            if matches!(ev.key, Key::Text(_)) {
                after_a_link(host, id);
            }
            false
        })
        .on_input_paste(move |host: &mut H, content: &ClipboardContent, tx: &mut Tx| {
            after_a_link(host, id);
            pictures::pasted(host, id, content, Place::Text, tx.clock())
        })
        .on_input_press(move |host: &mut H, press: &InputPress, _: &mut Tx| picked::pressed(host, id, press))
        .build(&scheme.kit)
        .key(id.key(key(Field::Body)))
        .on_layout_tx(move |host: &mut H, [_, _, width, _]: [f32; 4], tx: &mut Tx| {
            // Where it is changes with every scroll, and nothing of the message with that.
            let column = width - 2.0 * padding;
            match host.dock_mut().writing_mut(id).filter(|writing| writing.column != Some(column)) {
                Some(writing) => writing.column = Some(column),
                None => tx.live_only(),
            }
        })
        .on_drop_text(move |host: &mut H, text: &str, tx: &mut Tx| drop_text(host, id, Field::Body, text, tx));
    // In line with the header's labels.
    dropping::message::<H>(picked::over::<H>(body, id, writing, scheme), id).px(space::MD).py(space::SM)
}

/// What goes in next right after a link in composer `id`'s message isn't part of it ([`link::end_with_it`]).
fn after_a_link<H: ComposerHost>(host: &mut H, id: ComposerId) {
    if let Some(writing) = host.dock_mut().writing_mut(id) {
        link::end_with_it(writing.edit_mut(Field::Body));
    }
}

/// `field` of a composer that waits to start, holding what the person types ahead in `edit`: where
/// that field will be, and as tall, so it stays put as the composer starts.
pub(crate) fn ahead<H: ComposerHost>(id: ComposerId, field: Field, edit: &TextEdit, rows: usize, k: &Kit) -> El {
    let entered = move |host: &mut H, focused: bool, _: &mut Tx| {
        if focused && host.dock().front() != Some(id) {
            host.dock_mut().bring_forward(id);
        }
    };
    if field.takes_people() {
        let input = TextInput::new(edit).plain().width(None).label(field.name()).spellcheck(false);
        let input = input
            .placeholder(EXAMPLE)
            .on_edit_opt(move |host: &mut H| host.dock_mut().ahead_mut(id))
            .on_focus_change(entered)
            .on_key(move |host: &mut H, ev: &KeyEvent, _: &mut Tx| match host.dock_mut().ahead_mut(id) {
                Some(ahead) if ListKey::of(ahead, ev) == Some(ListKey::Choose) => {
                    recipients::end_entry(ahead);
                    true
                }
                _ => false,
            })
            .on_input_paste(move |host: &mut H, content: &ClipboardContent, tx: &mut Tx| {
                if pictures::pasted(host, id, content, Place::Files, tx.clock()) {
                    return true;
                }
                match host.dock_mut().ahead_mut(id) {
                    Some(ahead) if is_across_lines(content.text()) => {
                        recipients::paste_words(ahead, content.text());
                        true
                    }
                    _ => false,
                }
            })
            .build(k)
            .key(id.key(key(field)))
            .child(takes_drops().on_drop_text(move |host: &mut H, text: &str, _: &mut Tx| {
                if let Some(ahead) = host.dock_mut().ahead_mut(id) {
                    ahead.set_caret(ahead.text.len());
                    recipients::paste_words(ahead, text);
                }
            }));
        return col().w_full().px(space::MD).child(labelled(k, field.name(), input));
    }
    let message = writing_area(edit)
        .plain()
        .width(None)
        .wrap_anywhere()
        .rows(rows)
        .label(field.name())
        .on_edit_opt(move |host: &mut H| host.dock_mut().ahead_mut(id))
        .on_change(move |host: &mut H, tx: &mut Tx| host.dock_mut().typed_ahead(id, tx.clock()))
        .on_focus_change(entered)
        .on_input_paste(move |host: &mut H, content: &ClipboardContent, tx: &mut Tx| {
            pictures::pasted(host, id, content, Place::Text, tx.clock())
        })
        .build(k)
        .key(id.key(key(field)));
    dropping::message::<H>(message, id).px(space::MD).py(space::SM)
}

/// A header row: the quiet label, the control beside it, and a hairline under both.
fn labelled(k: &Kit, label: &str, control: El) -> El {
    let line = row()
        .w_full()
        .min_h(ROW_HEIGHT)
        .gap(space::SM)
        .center_y()
        .child(text(label.to_owned()).font(k.ty.ui).color(k.c.text_muted).w(LABEL_WIDTH).a11y_hidden())
        .child(control.grow(1.0).min_w(0.0));
    col().w_full().child(line).child(el().w_full().h(1.0).fill(k.c.border_muted))
}

/// A header field. Given the keyboard by a key, an alert or Tab while a long message has scrolled
/// it out of view, it scrolls back into view, so nothing is typed where it can't be seen.
fn field<H: ComposerHost>(id: ComposerId, writing: &Writing, field: Field, k: &Kit) -> El {
    let mut input = TextInput::new(writing.edit(field))
        .plain()
        .width(None)
        .label(field.name())
        .reveal_caret_on_focus(!writing.comes_up);
    input = match field {
        Field::To => input.placeholder(EXAMPLE).spellcheck(false),
        Field::Cc | Field::Bcc => input.spellcheck(false),
        Field::Subject => input.text_style(k.ty.ui_medium),
        Field::Body => input,
    };
    if field.takes_people() {
        input = input
            // A person's chip copies as their address, not the name it shows.
            .pill_copy_text(|entry| Some(entry.to_owned()))
            .auto_complete(AutoComplete::List)
            .active_descendant(suggestions::active_row(id, writing, field))
            .on_key(move |host: &mut H, ev: &KeyEvent, tx: &mut Tx| {
                suggestions::on_key(host, id, field, ev, tx.clock()) || returned(host, id, field, ev, tx.clock())
            });
    }
    input
        .on_edit_opt(move |host: &mut H| host.dock_mut().edit_mut(id, field))
        .on_change(move |host: &mut H, tx: &mut Tx| {
            typed(host, id, field, tx);
            if field.takes_people() {
                suggestions::suggest(host, id, field);
            }
        })
        .on_focus_change(move |host: &mut H, focused, tx: &mut Tx| entered(host, id, field, focused, tx.clock()))
        .on_input_paste(move |host: &mut H, content: &ClipboardContent, tx: &mut Tx| {
            pictures::pasted(host, id, content, Place::Files, tx.clock())
                || pasted(host, id, field, content.text(), tx.clock())
        })
        .build(k)
        .key(id.key(key(field)))
        .child(drop_zone::<H>(id, field))
}

/// Return in address `field` of composer `id`, which ends the entry typed there. True for that key: a
/// word still being composed keeps it.
fn returned<H: ComposerHost>(host: &mut H, id: ComposerId, field: Field, ev: &KeyEvent, now: f64) -> bool {
    let Some(writing) = host.dock_mut().writing_mut(id) else { return false };
    let edit = writing.edit_mut(field);
    if ListKey::of(edit, ev) != Some(ListKey::Choose) {
        return false;
    }
    if recipients::end_entry(edit) {
        writing.typed(field, now);
    }
    true
}

/// What takes text let go anywhere on header `field`, over all of it: the field's editor would
/// take it by its own rule, dropping the breaks between lines and running the words either side
/// together, where a header field has a rule of its own for them ([`dropped`]). It takes drops
/// alone, so the pointer and the keyboard still reach the editor under it.
fn drop_zone<H: ComposerHost>(id: ComposerId, field: Field) -> El {
    takes_drops().on_drop_text(move |host: &mut H, text: &str, tx: &mut Tx| drop_text(host, id, field, text, tx))
}

/// An element over all of the field it is in, drawing nothing.
fn takes_drops() -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden()
}

/// Text dragged from another app and let go over composer `id`'s `field`: once the place in the
/// field's text under the pointer is read, it goes in there.
fn drop_text<H: ComposerHost>(host: &mut H, id: ComposerId, field: Field, text: &str, tx: &mut Tx) {
    let text = text.to_owned();
    let place = move |host: &mut H, at: Option<usize>, tx: &mut Tx| dropped(host, id, field, &text, at, tx.clock());
    match tx.drop_point() {
        Some(point) => tx.text_offset_at(editor_key(id, field), point.window_x, point.window_y, place),
        None => place(host, None, tx),
    }
}

/// Puts `text`, dropped on `field`, in at byte `at` of its text, or after it when the pointer was
/// past its words: in the message as it is, in Subject on one line ([`joined_lines`]). In an
/// address field its lines are entries that join the field's after them ([`recipients::paste`]), as
/// one placed inside another entry would break both. The field then has the keyboard, the caret
/// after what went in, as a field that takes a drop does.
fn dropped<H: ComposerHost>(host: &mut H, id: ComposerId, field: Field, text: &str, at: Option<usize>, now: f64) {
    if joined_lines(text).is_empty() {
        return;
    }
    let Some(writing) = host.dock_mut().writing_mut(id) else { return };
    let edit = writing.edit_mut(field);
    let end = edit.text.len();
    let added = match field {
        Field::To | Field::Cc | Field::Bcc => {
            edit.set_caret(end);
            recipients::paste(edit, text);
            writing.focus(field);
            writing.typed(field, now);
            return;
        }
        Field::Subject => {
            edit.set_caret(at.unwrap_or(end));
            joined_lines(text)
        }
        Field::Body => {
            edit.set_caret(at.unwrap_or(end));
            text.to_owned()
        }
    };
    edit.paste(&added);
    writing.focus(field);
    writing.typed(field, now);
}

/// The key path of `field`'s editor, the element a point is read against for a place in its
/// text: rune-kit keeps it under the field's own key, in its value row in a one-line field.
fn editor_key(id: ComposerId, field: Field) -> String {
    let editor = if field == Field::Body { "input" } else { "value/input" };
    format!("{}/{editor}", id.key(key(field)))
}

/// Pastes `text` across lines into header `field`, which holds one line, over what is selected there:
/// in Subject each break is a space, in an address field it starts the next entry, where the field
/// alone would drop the breaks and run the words either side together. `false`, for the field's own
/// paste, when it is all on one line.
fn pasted<H: ComposerHost>(host: &mut H, id: ComposerId, field: Field, text: &str, now: f64) -> bool {
    if !is_across_lines(text) {
        return false;
    }
    let Some(writing) = host.dock_mut().writing_mut(id) else { return true };
    match field {
        Field::To | Field::Cc | Field::Bcc => {
            recipients::paste(writing.edit_mut(field), text);
        }
        Field::Subject | Field::Body => {
            writing.edit_mut(field).paste(&joined_lines(text));
        }
    }
    writing.typed(field, now);
    true
}

/// Whether `text` goes on past its first line.
fn is_across_lines(text: &str) -> bool {
    text.trim_matches(ends_line).contains(ends_line)
}

/// Shows or hides the Bcc row. It can't hide while anyone is in it: they would get the message
/// unseen. Tab passes it by, on its way from To to the next field: the person types on without
/// looking, and ⌥⌘3 goes to Bcc.
fn bcc_button<H: ComposerHost>(id: ComposerId, writing: &Writing, k: &Kit) -> El {
    let shows = writing.shows_bcc();
    let mut button = Button::new(if shows { "Hide Bcc" } else { "Bcc" })
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .help(if writing.has_bcc() { "Remove the Bcc recipients to hide the field" } else { "Show or Hide Bcc" })
        .on_press(move |host: &mut H| toggle_bcc(host, id));
    if writing.has_bcc() {
        button = button.state(State::Disabled);
    }
    button.build(k).key(id.key("bcc-toggle")).focusable(false)
}

/// Whether `draft` goes from an address its account doesn't send from, removed since the person chose
/// it or not listed yet: nothing goes from there ([`ore_core::Unsendable::NotFrom`]).
pub(crate) fn is_from_unavailable<H: ComposerHost>(host: &H, draft: &Draft) -> bool {
    host.store().account(draft.account).is_some_and(|account| !account.can_send_from(&draft.from))
}

/// The address the message goes from, among every account's own and its aliases; nothing while there
/// is only the one. One its account doesn't send from still shows, saying so: the message goes nowhere
/// until the person chooses another.
fn from<H: ComposerHost>(host: &H, id: ComposerId, writing: &Writing, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let accounts = host.store().accounts();
    let draft = &writing.draft;
    let unavailable = is_from_unavailable(host, draft);
    if !unavailable && accounts.len() < 2 && accounts.iter().all(|account| account.other_senders().next().is_none()) {
        return None;
    }
    let choices = accounts.iter().flat_map(|account| account.senders().into_iter().map(|sender| (account.id, sender)));
    let option =
        |(account, sender): (AccountId, Address)| SelectOption::new(choice(account, &sender.email), sender.to_string());
    let gone = unavailable.then(|| option((draft.account, Address::email(&draft.from))).disabled(true));
    let options: Vec<SelectOption> = gone.into_iter().chain(choices.map(option)).collect();
    let account = host.store().account(draft.account);
    let current = account.map(|account| choice(account.id, &account.sender(&draft.from).email));
    let select = Select::options(id.key("from"), &options)
        .current(current.as_deref())
        .label("From")
        .open(from_open(host, id).is_some())
        .on_toggle_tx(move |host: &mut H, tx: &mut Tx| toggle_from(host, id, tx.text_focused()))
        .on_close(move |host: &mut H| close_from(host, id))
        .on_choose(move |host: &mut H, chosen: &str, tx: &mut Tx| choose_from(host, id, chosen, tx.clock()))
        .build(k, layer);
    let says = unavailable.then(|| {
        text("Not one of this account’s addresses. Choose another to send from.")
            .key(id.key("from-unavailable"))
            .font(k.ty.caption())
            .color(k.c.warning.fg)
            .wrap()
            // Under the address, which stands in from the menu's edge.
            .px(space::SM)
            .pb(space::SM)
    });
    let from = col().w_full().child(row().w_full().child(select)).children(says);
    Some(if unavailable { from.pt(space::XS) } else { from })
}

/// How the From menu names `email` of `account`.
fn choice(account: AccountId, email: &str) -> String {
    format!("{}:{email}", account.0)
}

/// The account and address `chosen` names in the From menu, while the account is there.
fn chosen<'a>(accounts: &'a [Account], chosen: &'a str) -> Option<(&'a Account, &'a str)> {
    let (account, email) = chosen.split_once(':')?;
    let account = account.parse().ok().map(AccountId)?;
    Some((accounts.iter().find(|a| a.id == account)?, email))
}

/// Whether the person was typing as they opened composer `id`'s From menu, while it is open.
fn from_open<H: ComposerHost>(host: &H, id: ComposerId) -> Option<bool> {
    match host.dock().composer(id)?.questions.asked() {
        Some(Asking::InMenu(InMenu::From { typing })) => Some(*typing),
        _ => None,
    }
}

/// Opens composer `id`'s From menu, the person `typing` in it or not, or closes it.
fn toggle_from<H: ComposerHost>(host: &mut H, id: ComposerId, typing: bool) {
    if from_open(host, id).is_some() {
        close_from(host, id);
    } else {
        ask(host, id, Asking::InMenu(InMenu::From { typing }));
    }
}

/// Closes composer `id`'s From menu. Who was typing as they opened it types on where they were, as after
/// any other menu of the composer's: Rune leaves the keyboard on what opened a list of choices, where
/// words go nowhere. Who came to it by Tab stays on it.
fn close_from<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let typing = from_open(host, id) == Some(true);
    stop_asking(host, id);
    if typing && let Some(writing) = host.dock_mut().writing_mut(id) {
        writing.refocus();
    }
}

fn choose_from<H: ComposerHost>(host: &mut H, id: ComposerId, choice: &str, now: f64) {
    close_from(host, id);
    let Some((account, email)) = chosen(host.store().accounts(), choice).map(|(a, e)| (a.clone(), e.to_owned())) else {
        return;
    };
    if let Some(writing) = host.dock_mut().writing_mut(id) {
        writing.send_from(&account, &email, now);
    }
}

fn toggle_bcc<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let Some(writing) = host.dock_mut().writing_mut(id) else { return };
    if writing.shows_bcc() { writing.hide_bcc() } else { writing.focus(Field::Bcc) }
}

/// The keyboard came to composer `id`'s `field`, however it did: it goes back there when the
/// composer comes in front again, and it is in front now. Or the keyboard left it.
fn entered<H: ComposerHost>(host: &mut H, id: ComposerId, field: Field, focused: bool, now: f64) {
    let Some(writing) = host.dock_mut().writing_mut(id) else { return };
    if !focused {
        return writing.left(field, now);
    }
    writing.entered(field);
    if host.dock().front() != Some(id) {
        host.dock_mut().bring_forward(id);
    }
}

/// What the person typed in composer `id`'s `field` goes into its draft; what they undid there, or did
/// again, does as it was, no address made a chip anew.
fn typed<H: ComposerHost>(host: &mut H, id: ComposerId, field: Field, tx: &Tx) {
    let Some(writing) = host.dock_mut().writing_mut(id) else { return };
    match tx.input_cause() {
        Some(InputCause::Undo | InputCause::Redo) => writing.changed(field, tx.clock()),
        _ => writing.typed(field, tx.clock()),
    }
    if field == Field::Body {
        pictures::bring_along(host, id, tx.clock());
    }
}

/// The key of a field's element, after its composer's.
pub(crate) fn key(field: Field) -> &'static str {
    match field {
        Field::To => "to",
        Field::Cc => "cc",
        Field::Bcc => "bcc",
        Field::Subject => "subject",
        Field::Body => "body",
    }
}

#[cfg(test)]
mod tests;
