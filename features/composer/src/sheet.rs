//! What a composer that is written in shows wherever it is: its head, the message and what the
//! draft encloses, then the files, the formatting and assistant bars and the actions at its foot.
//! The corner's panel and the answer under a conversation each lay these out in their own frame.

use ore_ui::{Scheme, icons, space};
use rune::{El, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit, State};

use crate::dock::ComposerId;
use crate::leaving::{ask_to_discard, send};
use crate::writing::Writing;
use crate::{ComposerHost, assist, enclosed, fields, files, formatting, keys, scheduling};

/// `head` over the message, `rows` lines at the least and growing with what is written, and what
/// the draft encloses under it: what scrolls, where the composer scrolls itself.
pub(crate) fn message<H: ComposerHost>(
    host: &H,
    id: ComposerId,
    writing: &Writing,
    head: El,
    rows: usize,
    scheme: &Scheme,
) -> El {
    col()
        .key(id.key("page"))
        .w_full()
        .child(head)
        .child(fields::body::<H>(host, id, writing, rows, scheme))
        .children(enclosed::view(host, id, writing, scheme))
}

/// What stands under the message: the files, the formatting and assistant bars while they show, the time
/// a message taken back was scheduled for, and the actions.
pub(crate) fn foot<H: ComposerHost>(
    host: &H,
    id: ComposerId,
    writing: &Writing,
    scheme: &Scheme,
    layer: &mut Vec<El>,
) -> Vec<El> {
    let k = &scheme.kit;
    let mut foot: Vec<El> = Vec::new();
    foot.extend(files::shelf::view(host, id, scheme));
    foot.extend(formatting::bar(host, id, writing, k, layer));
    foot.extend(assist::bar(host, id, writing, k, layer));
    foot.extend(scheduling::taken_back(host, id, writing, k));
    foot.push(actions::<H>(host, id, writing, k, layer));
    foot
}

/// Send and Schedule Send, Attach, Insert Photo, Formatting Options, Write with AI and, apart from
/// them, Discard.
fn actions<H: ComposerHost>(host: &H, id: ComposerId, writing: &Writing, k: &Kit, layer: &mut Vec<El>) -> El {
    let keyboard = host.keyboard();
    let mut send_button = Button::new("Send")
        .variant(ButtonVariant::Submit)
        .icon(&icons::SEND)
        .on_press(move |host: &mut H| send(host, id));
    if let Some(hint) = keyboard.hint(&keys::SEND) {
        send_button = send_button.shortcut(hint);
    }
    if let Err(why) = host.dock().ready(id) {
        send_button = send_button.help(why.help());
        if !why.is_waited_for() {
            send_button = send_button.state(State::Disabled);
        }
    }
    let mut attach = IconButton::new(&icons::PAPERCLIP)
        .variant(IconButtonVariant::GhostMuted)
        .label("Attach Files…")
        .on_press(move |_: &mut H, tx: &mut Tx| files::choose::<H>(id, tx));
    if let Some(hint) = keyboard.hint(&keys::ATTACH) {
        attach = attach.shortcut(hint);
    }
    let insert_photo = IconButton::new(&icons::INSERT_PHOTO)
        .variant(IconButtonVariant::GhostMuted)
        .label("Insert Photo…")
        .on_press(move |_: &mut H, tx: &mut Tx| files::choose_pictures::<H>(id, tx));
    let formatting_options = IconButton::new(&icons::FORMATTING)
        .variant(IconButtonVariant::GhostMuted)
        .label("Formatting Options")
        .pressed(writing.shows_formatting)
        .on_press(move |host: &mut H| {
            if let Some(writing) = host.dock_mut().writing_mut(id) {
                writing.shows_formatting = !writing.shows_formatting;
            }
        });
    let mut discard = IconButton::new(&icons::TRASH)
        .variant(IconButtonVariant::GhostMuted)
        .label("Discard Draft")
        .on_press(move |host: &mut H| ask_to_discard(host, id));
    if let Some(hint) = keyboard.hint(&keys::DISCARD) {
        discard = discard.shortcut(hint);
    }
    row()
        .key(id.key("actions"))
        .w_full()
        .px(space::MD)
        .py(space::SM)
        .gap(space::SM)
        .center_y()
        .child(send_button.build(k).key(id.key("send")))
        .child(scheduling::button(host, id, k, layer))
        .child(attach.build(k).key(id.key("attach")))
        .child(insert_photo.build(k).key(id.key("insert-photo")))
        .child(formatting_options.build(k).key(id.key("formatting")))
        .children(assist::button(host, id, writing, k))
        .child(el().grow(1.0))
        .child(discard.build(k).key(id.key("discard")))
}
