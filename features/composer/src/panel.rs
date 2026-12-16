//! A composer as its pane shows it: its fields, its files and its actions, or a loader until what
//! it starts from is read. Files dropped on it attach to it.

use ore_ui::{Scheme, icons, space, widgets};
use rune::{El, ScrollSpec, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit, Loader, State};

use crate::dock::ComposerId;
use crate::leaving::{ask_to_discard, send};
use crate::writing::{Place, Writing};
use crate::{ComposerHost, assist, enclosed, fields, files, formatting, keys, scheduling};

/// The widest what is written runs: a comfortable line of a message, in a pane however wide.
const MEASURE: f32 = 96.0 * space::GRID;

/// Composer `id`, filling the pane it is written in; none once it has closed. Its menus go into
/// `layer`.
pub(crate) fn view<H: ComposerHost>(host: &H, id: ComposerId, scheme: &Scheme, layer: &mut Vec<El>) -> Option<El> {
    let composer = host.dock().composer(id)?;
    let k = &scheme.kit;
    let panel = col()
        .key(id.key("panel"))
        .w_full()
        .h_full()
        .min_h(0.0)
        .role("group")
        .label(composer.title().to_owned())
        .preserve_focus_on_press(true)
        // A press on its margins or labels gives it the keyboard back, as a click in a window
        // does; one on a button inside leaves the keyboard where it was.
        .on_press(move |host: &mut H| host.dock_mut().bring_forward(id));
    let Some(writing) = composer.writing() else {
        // Until what it starts from is read, a reply or a draft written elsewhere takes no
        // typing, which that would write over.
        let loader = Loader::new().size(20.0).build(k);
        return Some(panel.child(col().key(id.key("preparing")).w_full().grow(1.0).center().child(loader)));
    };
    let page = col()
        .w_full()
        .max_w(MEASURE)
        .child(fields::header(host, id, writing, scheme, layer))
        .child(fields::body::<H>(host, id, writing, scheme))
        .children(enclosed::view(host, id, writing, scheme));
    let page = col()
        .key(id.key("page"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .scroll(ScrollSpec::default())
        .child(page);
    let foot = col()
        .w_full()
        .max_w(MEASURE)
        .children(files::chips::<H>(id, writing, scheme))
        .children(formatting::bar(host, id, writing, k, layer))
        .children(assist::bar(host, id, writing, k, layer))
        .child(actions::<H>(host, id, writing, k, layer));
    let panel = panel
        .on_key_preview(move |host: &mut H, ev: &rune::KeyEvent, tx: &mut Tx| keys::on_key(host, id, ev, tx))
        .child(page)
        .child(col().w_full().items_center().child(foot));
    Some(takes_files::<H>(panel, id, composer.dropping, k))
}

/// Files dropped anywhere on a composer that has started attach to it; while
/// they are dragged over it, it says so.
fn takes_files<H: ComposerHost>(panel: El, id: ComposerId, dropping: bool, k: &Kit) -> El {
    let panel = panel
        .on_drop_files(move |host: &mut H, paths: &[std::path::PathBuf], _: &mut Tx| {
            host.dock_mut().bring_forward(id);
            files::expect(host, id, paths.to_vec(), Place::Files);
        })
        .on_drop_hover(move |host: &mut H, over: bool, _: &mut Tx| {
            if let Some(composer) = host.dock_mut().composer_mut(id) {
                composer.dropping = over;
            }
        });
    if dropping { panel.child(widgets::drop_target(k, &icons::PAPERCLIP, "Drop to Attach")) } else { panel }
}

/// Send and Schedule Send, Attach, Insert Photo, Formatting Options, Write with AI and, apart from
/// them, Discard.
fn actions<H: ComposerHost>(host: &H, id: ComposerId, writing: &Writing, k: &Kit, layer: &mut Vec<El>) -> El {
    let can_send = writing.can_send();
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
        .child(scheduling::button(host, id, writing, k, layer))
        .child(attach.build(k).key(id.key("attach")))
        .child(insert_photo.build(k).key(id.key("insert-photo")))
        .child(formatting_options.build(k).key(id.key("formatting")))
        .children(assist::button(host, id, writing, k))
        .child(el().grow(1.0))
        .child(discard.build(k).key(id.key("discard")))
}
