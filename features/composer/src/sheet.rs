//! What a composer that is written in shows wherever it is: its head, the message and what the
//! draft encloses, then the files, the formatting and assistant bars and the actions at its foot.
//! The corner's panel and the answer under a conversation each lay these out in their own frame.
//! Files dropped on either attach to it.

use ore_ui::{Scheme, icons, space, widgets};
use rune::{El, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit, State};

use crate::dock::ComposerId;
use crate::files::Place;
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

/// What stands under the message: the files, the formatting and assistant bars while they show,
/// and the actions.
pub(crate) fn foot<H: ComposerHost>(
    host: &H,
    id: ComposerId,
    writing: &Writing,
    scheme: &Scheme,
    layer: &mut Vec<El>,
) -> Vec<El> {
    let k = &scheme.kit;
    let mut foot: Vec<El> = Vec::new();
    foot.extend(files::chips::<H>(id, writing, scheme));
    foot.extend(formatting::bar(host, id, writing, k, layer));
    foot.extend(assist::bar(host, id, writing, k, layer));
    foot.push(actions::<H>(host, id, writing, k, layer));
    foot
}

/// Files dropped anywhere on a composer that has started, minimized or not, attach to it; while
/// they are dragged over it, it says so.
pub(crate) fn takes_files<H: ComposerHost>(frame: El, id: ComposerId, dropping: bool, k: &Kit) -> El {
    let frame = frame
        .on_drop_files(move |host: &mut H, paths: &[std::path::PathBuf], _: &mut Tx| {
            host.dock_mut().bring_forward(id);
            files::expect(host, id, paths.to_vec(), Place::Files);
        })
        .on_drop_hover(move |host: &mut H, over: bool, _: &mut Tx| {
            if let Some(composer) = host.dock_mut().composer_mut(id) {
                composer.dropping = over;
            }
        });
    if dropping { frame.child(widgets::drop_target(k, &icons::PAPERCLIP, "Drop to Attach")) } else { frame }
}

/// Send and Schedule Send, Attach, Insert Photo, Formatting Options, Write with AI and, apart from
/// them, Discard.
fn actions<H: ComposerHost>(host: &H, id: ComposerId, writing: &Writing, k: &Kit, layer: &mut Vec<El>) -> El {
    let can_send = host.dock().can_send(id);
    let mut send_button = Button::new("Send")
        .variant(ButtonVariant::Submit)
        .icon(&icons::SEND)
        .shortcut(keys::SEND.to_string())
        .on_press(move |host: &mut H| send(host, id));
    if !can_send {
        send_button = send_button.state(State::Disabled);
    }
    let attach = IconButton::new(&icons::PAPERCLIP)
        .variant(IconButtonVariant::GhostMuted)
        .label("Attach Files…")
        .shortcut(keys::ATTACH.to_string())
        .on_press(move |_: &mut H, tx: &mut Tx| files::choose::<H>(id, tx));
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
    let discard = IconButton::new(&icons::TRASH)
        .variant(IconButtonVariant::GhostMuted)
        .label("Discard Draft")
        .shortcut(keys::DISCARD.to_string())
        .on_press(move |host: &mut H| ask_to_discard(host, id));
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
