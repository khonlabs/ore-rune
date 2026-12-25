//! A link in the message, as Gmail's Insert Link makes one: over what is selected, or over the
//! address itself where nothing is; with the caret on a link, its address to change, or the link
//! to take off. The bar's button (`<id>-format-link`) and ⌘K ask for the address in a dialog
//! (`<id>-link`, its field `<id>-link-address`); a bare address goes to the web, one with an @
//! by email.

use std::ops::Range;

use ore_ui::{icons, widgets};
use rune::{El, TextEdit, Tx, row};
use rune_kit::{Button, ButtonVariant, Dialog, IconButton, IconButtonVariant, Kit, TextInput};

use crate::ComposerHost;
use crate::asking::{Asking, ask, stop_asking};
use crate::dock::ComposerId;
use crate::formatting::change;
use crate::writing::Field;

/// The bar's link button: pressed on a link.
pub(crate) fn button<H: ComposerHost>(id: ComposerId, body: &TextEdit, k: &Kit) -> El {
    IconButton::new(&icons::LINK)
        .variant(IconButtonVariant::GhostMuted)
        .label("Insert Link")
        .pressed(body.active_link().is_some())
        .on_press(move |host: &mut H| ask_for(host, id))
        .build(k)
        .key(id.key("format-link"))
}

/// Asks for the address of the link in composer `id`'s message: the one the caret is on, to
/// change, or a new one.
pub(crate) fn ask_for<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let Some(writing) = host.dock().writing(id) else { return };
    if writing.assist.is_working() {
        return;
    }
    let address = linked(writing.edit(Field::Body)).map(|(_, href)| href).unwrap_or_default();
    let mut field = TextEdit::new(address);
    field.focused = true;
    let all = field.text.len();
    field.set_selection(0, all);
    ask(host, id, Asking::Link(Box::new(field)));
}

/// The dialog asking for the link's address, typed in `address`; Remove Link while the caret is
/// on one in `body`.
pub(crate) fn dialog<H: ComposerHost>(
    id: ComposerId,
    address: &TextEdit,
    body: &TextEdit,
    k: &Kit,
    layer: &mut Vec<El>,
) {
    let field = TextInput::new(address)
        .width(None)
        .label("Web address or email address")
        .placeholder("https://")
        .spellcheck(false)
        .on_edit_opt(move |host: &mut H| host.dock_mut().address_mut(id))
        .on_submit(move |host: &mut H, tx: &mut Tx| apply(host, id, tx.clock()))
        .build(k)
        .key(id.key("link-address"));
    let mut footer = row().gap(ore_ui::space::SM);
    if linked(body).is_some() {
        footer = footer.child(
            Button::new("Remove Link")
                .variant(ButtonVariant::Ghost)
                .on_press(move |host: &mut H, tx: &mut Tx| remove(host, id, tx.clock()))
                .build(k)
                .key(id.key("link-remove")),
        );
    }
    let mut done = Button::new("Apply").variant(ButtonVariant::Submit);
    if href(&address.text).is_none() {
        done = done.state(rune_kit::State::Disabled);
    }
    footer = footer
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .on_press(move |host: &mut H| stop_asking(host, id))
                .build(k)
                .key(id.key("link-cancel")),
        )
        .child(
            done.on_press(move |host: &mut H, tx: &mut Tx| apply(host, id, tx.clock()))
                .build(k)
                .key(id.key("link-apply"))
                .default_button(),
        );
    Dialog::new(id.key("link"), "Insert Link")
        .child(widgets::dialog_body(k, field))
        .footer(footer)
        .fit()
        .open(true)
        .on_close(move |host: &mut H| stop_asking(host, id))
        .build(k, layer);
}

/// Links what is selected to the address typed, the link the caret is on, or the address
/// itself where nothing is selected; nothing while no address is typed.
fn apply<H: ComposerHost>(host: &mut H, id: ComposerId, now: f64) {
    let typed = match host.dock().composer(id).and_then(|composer| composer.questions.asked()) {
        Some(Asking::Link(address)) => address.text.clone(),
        _ => return,
    };
    let Some(href) = href(&typed) else { return };
    stop_asking(host, id);
    change(host, id, now, |body| {
        let (start, end) = body.range();
        if start != end {
            body.set_link(Some(&href));
        } else if let Some((on, _)) = linked(body) {
            relink(body, on, Some(&href), start);
        } else {
            let words = typed.trim().to_owned();
            body.undo_group(|body| {
                body.insert(&words);
                body.set_selection(start, start + words.len());
                body.set_link(Some(&href));
            });
            body.set_caret(start + words.len());
        }
        end_with_it(body);
    });
}

/// Has what is typed next in `body` not be part of the link the caret stands right after: it is the
/// words that follow, as in every editor, where the field has them go on as those before the caret do.
pub(crate) fn end_with_it(body: &mut TextEdit) {
    let (at, end) = body.range();
    let ends = |marked: &rune::MarkRange| marked.end == at && matches!(marked.mark, rune::Mark::Link(_));
    if at == end && body.active_link().is_some() && body.marks().iter().any(ends) {
        body.set_link(None);
    }
}

/// Takes the link off what the caret is on, or what is selected.
fn remove<H: ComposerHost>(host: &mut H, id: ComposerId, now: f64) {
    stop_asking(host, id);
    change(host, id, now, |body| {
        let (start, end) = body.range();
        match linked(body) {
            Some((on, _)) if start == end => relink(body, on, None, start),
            _ => body.set_link(None),
        }
    });
}

/// Links `range` of `body` to `href`, or takes its link off, the caret going back to `caret`.
fn relink(body: &mut TextEdit, range: Range<usize>, href: Option<&str>, caret: usize) {
    body.set_selection(range.start, range.end);
    body.set_link(href);
    body.set_caret(caret);
}

/// The link the caret or the selection's start is on in `body`, and its address.
fn linked(body: &TextEdit) -> Option<(Range<usize>, String)> {
    let (at, _) = body.range();
    body.marks().iter().find_map(|marked| match &marked.mark {
        rune::Mark::Link(href) if marked.start <= at && at <= marked.end => Some((marked.range(), href.clone())),
        _ => None,
    })
}

/// The address `typed` links to: as typed with its scheme, by email with an @ and no scheme, else
/// on the web; `None` for nothing, or what no address has (spaces).
fn href(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() || typed.contains(char::is_whitespace) {
        return None;
    }
    let schemed = typed.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    Some(if schemed && (typed.contains("://") || typed.starts_with("mailto:") || typed.starts_with("tel:")) {
        typed.to_owned()
    } else if typed.contains('@') && !typed.contains('/') {
        format!("mailto:{typed}")
    } else {
        format!("https://{typed}")
    })
}

#[cfg(test)]
mod tests;
