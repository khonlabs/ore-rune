//! A composer's fields: From while there is a choice, To with the Bcc button, Cc, Bcc while it
//! shows, and Subject, each a quiet label beside its field over a hairline; then the message.

use ore_core::{Account, AccountId, ends_line, joined_lines, pasted_entries};
use ore_ui::{Scheme, space};
use rune::{ClipboardContent, El, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Select, SelectOption, State, TextArea, TextInput};

use crate::ComposerHost;
use crate::asking::{Asking, ask, stop_asking};
use crate::dock::ComposerId;
use crate::writing::{Field, Writing};

/// The labels' column, wide enough for "Subject".
const LABEL_WIDTH: f32 = 7.0 * space::GRID;
/// A row's least height: a regular control's, on the 8 pt grid.
const ROW_HEIGHT: f32 = 5.0 * space::GRID;
/// The message's least height in lines: enough to fill a composer in the corner below its
/// fields, so a press anywhere there lands in it.
const BODY_ROWS: usize = 14;

/// The rows above the message.
pub(crate) fn header<H: ComposerHost>(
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
    rows.child(labelled(k, "Subject", field::<H>(id, writing, Field::Subject, k)))
}

/// The message itself, plain text, growing with what is written in it. A word longer than a line,
/// a link pasted in say, breaks to fit rather than running out of sight past the composer's edge.
pub(crate) fn body<H: ComposerHost>(id: ComposerId, writing: &Writing, scheme: &Scheme) -> El {
    TextArea::new(writing.edit(Field::Body))
        .plain()
        .width(None)
        .wrap_anywhere()
        .rows(BODY_ROWS)
        .label(Field::Body.name())
        .reveal_caret_on_focus(true)
        .on_edit(move |host: &mut H| host.dock_mut().edit_mut(id, Field::Body))
        .on_change(move |host: &mut H, tx: &mut Tx| typed(host, id, Field::Body, tx.clock()))
        .on_focus_change(move |host: &mut H, focused, _: &mut Tx| entered(host, id, Field::Body, focused))
        .build(&scheme.kit)
        .key(id.key(key(Field::Body)))
        // In line with the header's labels.
        .px(space::MD)
        .py(space::SM)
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
    let mut input =
        TextInput::new(writing.edit(field)).plain().width(None).label(field.name()).reveal_caret_on_focus(true);
    input = match field {
        Field::To => input.placeholder("name@example.com").spellcheck(false),
        Field::Cc | Field::Bcc => input.spellcheck(false),
        Field::Subject => input.text_style(k.ty.ui_medium),
        Field::Body => input,
    };
    input
        .on_edit(move |host: &mut H| host.dock_mut().edit_mut(id, field))
        .on_change(move |host: &mut H, tx: &mut Tx| typed(host, id, field, tx.clock()))
        .on_focus_change(move |host: &mut H, focused, _: &mut Tx| entered(host, id, field, focused))
        .on_input_paste(move |host: &mut H, content: &ClipboardContent, _: &mut Tx| {
            pasted(host, id, field, content.text())
        })
        .build(k)
        .key(id.key(key(field)))
}

/// Pastes `text` across lines into header `field`, which holds one line: in Subject each break is a
/// space, in an address field it starts the next entry, where the field alone would drop the
/// breaks and run the words either side together. `false`, for the field's own paste, when there
/// is no break.
fn pasted<H: ComposerHost>(host: &mut H, id: ComposerId, field: Field, text: &str) -> bool {
    if !text.contains(ends_line) {
        return false;
    }
    let one_line = match field {
        Field::To | Field::Cc | Field::Bcc => pasted_entries(text),
        Field::Subject | Field::Body => joined_lines(text),
    };
    host.dock_mut().edit_mut(id, field).paste(&one_line);
    true
}

/// Shows or hides the Bcc row. It can't hide while anyone is in it: they would get the message
/// unseen.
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
    button.build(k).key(id.key("bcc-toggle"))
}

/// The address the message goes from, among every account's own and its aliases; nothing while
/// there is only the one.
fn from<H: ComposerHost>(host: &H, id: ComposerId, writing: &Writing, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let accounts = host.store().accounts();
    if accounts.len() < 2 && accounts.iter().all(|account| account.aliases.is_empty()) {
        return None;
    }
    let options: Vec<SelectOption> = accounts
        .iter()
        .flat_map(|account| {
            account
                .senders()
                .into_iter()
                .map(|sender| SelectOption::new(choice(account.id, &sender.email), sender.to_string()))
        })
        .collect();
    let current = accounts
        .iter()
        .find(|account| account.id == writing.draft.account)
        .map(|account| choice(account.id, &account.sender(&writing.draft.from).email));
    let open = matches!(host.dock().composer(id).and_then(|c| c.asking.as_ref()), Some(Asking::From));
    let select = Select::options(id.key("from"), &options)
        .current(current.as_deref())
        .label("From")
        .open(open)
        .on_toggle(move |host: &mut H| toggle_from(host, id))
        .on_close(move |host: &mut H| stop_asking(host, id))
        .on_choose(move |host: &mut H, chosen: &str, tx: &mut Tx| choose_from(host, id, chosen, tx.clock()))
        .build(k, layer);
    Some(row().w_full().child(select))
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

fn choose_from<H: ComposerHost>(host: &mut H, id: ComposerId, choice: &str, now: f64) {
    stop_asking(host, id);
    let Some((account, email)) = chosen(host.store().accounts(), choice).map(|(a, e)| (a.clone(), e.to_owned())) else {
        return;
    };
    if let Some(writing) = host.dock_mut().writing_mut(id) {
        writing.send_from(&account, &email, now);
    }
}

fn toggle_from<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let open = matches!(host.dock().composer(id).and_then(|c| c.asking.as_ref()), Some(Asking::From));
    if open { stop_asking(host, id) } else { ask(host, id, Asking::From) }
}

fn toggle_bcc<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let Some(writing) = host.dock_mut().writing_mut(id) else { return };
    if writing.shows_bcc() { writing.hide_bcc() } else { writing.focus(Field::Bcc) }
}

/// The keyboard came to composer `id`'s `field`: it goes back there when the composer is expanded
/// again.
fn entered<H: ComposerHost>(host: &mut H, id: ComposerId, field: Field, focused: bool) {
    if let Some(writing) = host.dock_mut().writing_mut(id).filter(|_| focused) {
        writing.entered(field);
    }
}

/// What the person typed in composer `id`'s `field` goes into its draft.
fn typed<H: ComposerHost>(host: &mut H, id: ComposerId, field: Field, now: f64) {
    if let Some(writing) = host.dock_mut().writing_mut(id) {
        writing.typed(field, now);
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
