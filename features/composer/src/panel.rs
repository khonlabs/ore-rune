//! The dock and each composer in it: a title bar that minimizes, resizes and closes the composer,
//! and while it is expanded its fields, its files and its actions. Files dropped on a composer
//! attach to it.

use ore_ui::{Scheme, icons, space};
use rune::{El, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Loader, State};

use crate::dock::{Composer, ComposerId, Dock};
use crate::leaving::{ask_to_discard, close, send};
use crate::{ComposerHost, Layers, fields, files, keys};

/// An expanded composer's size in the corner, in points.
const EXPANDED: (f32, f32) = (70.0 * space::GRID, 70.0 * space::GRID);
/// A minimized composer's width: its title bar alone.
const MINIMIZED_WIDTH: f32 = 30.0 * space::GRID;
/// The narrowest a minimized composer gets where room is short: its title cut short, its buttons
/// whole.
const MINIMIZED_MIN_WIDTH: f32 = 15.0 * space::GRID;
/// The space between composers side by side.
const GAP: f32 = space::MD;
/// The title bar's height: a large control's.
const TITLE_HEIGHT: f32 = 5.0 * space::GRID;
/// How far the dock keeps from the window's edges, as the notices do.
const EDGE: f32 = space::MD;
/// How far a composer filling the window keeps from its edges.
const FULL_SIZE_INSET: f32 = space::XL + space::SM;

/// The dock's layers: the composers in the corner and, while one fills the window, the dimming
/// behind it and that one. Nothing while no composer is open.
pub(crate) fn dock<H: ComposerHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> Layers {
    let dock = host.dock();
    let k = &scheme.kit;
    let expanded = dock.expanded();
    let full = expanded.filter(|_| dock.is_full_size());
    let corner: Vec<El> = dock
        .composers()
        .iter()
        .filter(|composer| Some(composer.id) != full)
        .map(|composer| panel(host, composer, Some(composer.id) == expanded, scheme, layer))
        .collect();
    // Across the window's foot and up to its top, so a composer fits in the room there is; it
    // takes the pointer only where a composer is.
    let corner = (!corner.is_empty()).then(|| {
        let edge = Some(EDGE);
        row().key("composer-dock").pin(edge, edge, edge, edge).justify_end().items_end().gap(GAP).children(corner)
    });
    let mut full_size = Vec::new();
    if let Some(composer) = full.and_then(|id| dock.composer(id)) {
        // Clicking the dimmed window behind sends the composer back to the corner.
        let scrim = el()
            .key("composer-scrim")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(k.c.scrim)
            .a11y_hidden()
            .on_press(|host: &mut H| host.dock_mut().exit_full_size());
        let inset = Some(FULL_SIZE_INSET);
        full_size.push(scrim);
        full_size.push(panel(host, composer, true, scheme, layer).pin(inset, inset, inset, inset));
    }
    Layers { corner, full_size }
}

/// How far from the window's trailing edge the composers in the corner reach along its foot, room
/// allowing: none while none is there.
pub(crate) fn footprint(dock: &Dock) -> f32 {
    let full = dock.expanded().filter(|_| dock.is_full_size());
    let widths: Vec<f32> = dock
        .composers()
        .iter()
        .filter(|composer| Some(composer.id) != full)
        .map(|composer| if Some(composer.id) == dock.expanded() { EXPANDED.0 } else { MINIMIZED_WIDTH })
        .collect();
    if widths.is_empty() {
        return 0.0;
    }
    EDGE + widths.iter().sum::<f32>() + GAP * (widths.len() - 1) as f32
}

fn panel<H: ComposerHost>(host: &H, composer: &Composer, expanded: bool, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let id = composer.id;
    let full = expanded && host.dock().is_full_size();
    let mut panel = col()
        .key(id.key("panel"))
        .role("group")
        .label(composer.title().to_owned())
        .fill(c.layer_01)
        .radius(k.radius.lg)
        .clip_rounded(k.radius.lg)
        .border(1.0, c.border_muted)
        .preserve_focus_on_press(true)
        .child(title_bar::<H>(composer, expanded, full, k));
    // Where room is short, minimized composers give theirs up first.
    panel = match (expanded, full) {
        (true, true) => panel,
        (true, false) => panel.w(EXPANDED.0).h_full().max_h(EXPANDED.1).shrink().min_w(MINIMIZED_WIDTH),
        (false, _) => panel.w(MINIMIZED_WIDTH).shrink_by(20.0).min_w(MINIMIZED_MIN_WIDTH),
    };
    if expanded {
        // A press on its margins or labels gives it the keyboard back, as a click in a window
        // does; one on a button inside leaves the keyboard where it was.
        panel = panel
            .on_press(move |host: &mut H| host.dock_mut().expand(id))
            .child(el().w_full().h(1.0).fill(c.border_muted));
        panel = match composer.writing() {
            Some(writing) => panel
                .on_key_preview(move |host: &mut H, ev: &rune::KeyEvent, tx: &mut Tx| keys::on_key(host, id, ev, tx))
                .child(
                    col()
                        .key(id.key("page"))
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .scroll(ScrollSpec::default())
                        .child(fields::header(host, id, writing, scheme, layer))
                        .child(fields::body::<H>(id, writing, scheme)),
                )
                .children(files::chips::<H>(id, writing, scheme))
                .child(actions::<H>(id, writing.can_send(), k)),
            // Until what it starts from is read, a reply or a draft written elsewhere takes no
            // typing, which that would write over.
            None => panel.child(
                col().key(id.key("preparing")).w_full().grow(1.0).center().child(Loader::new().size(20.0).build(k)),
            ),
        };
    }
    if composer.writing().is_some() {
        panel = takes_files::<H>(panel, id, composer.dropping, k);
    }
    k.elevate(panel, &k.elevation.floating)
}

/// Files dropped anywhere on a composer that has started, minimized or not, attach to it; while
/// they are dragged over it, it says so.
fn takes_files<H: ComposerHost>(panel: El, id: ComposerId, dropping: bool, k: &Kit) -> El {
    let panel = panel
        .on_drop_files(move |host: &mut H, paths: &[std::path::PathBuf], _: &mut Tx| {
            host.dock_mut().expand(id);
            files::expect(host, id, paths.to_vec());
        })
        .on_drop_hover(move |host: &mut H, over: bool, _: &mut Tx| {
            if let Some(composer) = host.dock_mut().composer_mut(id) {
                composer.dropping = over;
            }
        });
    if dropping { panel.child(drop_target(k)) } else { panel }
}

/// Clicking the bar itself minimizes or expands the composer, as the title bars it imitates do.
fn title_bar<H: ComposerHost>(composer: &Composer, expanded: bool, full: bool, k: &Kit) -> El {
    let id = composer.id;
    let mut bar = row()
        .key(id.key("title-bar"))
        .w_full()
        .h(TITLE_HEIGHT)
        .pl(space::MD)
        .pr(space::SM)
        .gap(space::XS)
        .center_y()
        .child(
            text(composer.title().to_owned())
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate()
                .grow(1.0)
                .shrink()
                .role("heading"),
        );
    if expanded {
        let (glyph, label) =
            if full { (&icons::EXIT_FULL_SIZE, "Exit Full Size") } else { (&icons::FULL_SIZE, "Full Size") };
        bar = bar.child(
            bar_button(IconButton::new(glyph), label, label)
                .on_press(|host: &mut H| host.dock_mut().toggle_full_size())
                .build(k)
                .key(id.key("full-size")),
        );
    }
    let (glyph, label) = if expanded { (k.glyph.chevron_down, "Minimize") } else { (k.glyph.chevron_up, "Expand") };
    bar.child(
        bar_button(IconButton::new(glyph), label, label)
            .on_press(move |host: &mut H| toggle(host, id))
            .build(k)
            .key(id.key("minimize")),
    )
    .child(
        bar_button(IconButton::new(k.glyph.close), "Close", "Close and Keep Draft")
            .on_press(move |host: &mut H| close(host, id))
            .build(k)
            .key(id.key("close")),
    )
    .on_press(move |host: &mut H| toggle(host, id))
}

fn bar_button(button: IconButton, label: &str, help: &str) -> IconButton {
    button.variant(IconButtonVariant::GhostMuted).control_size(ControlSize::Small).label(label).help(help)
}

/// Send, Attach and, apart from them, Discard.
fn actions<H: ComposerHost>(id: ComposerId, can_send: bool, k: &Kit) -> El {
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
        .on_press_tx(move |_: &mut H, tx: &mut Tx| files::choose::<H>(id, tx));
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
        .child(attach.build(k).key(id.key("attach")))
        .child(el().grow(1.0))
        .child(discard.build(k).key(id.key("discard")))
}

/// Covers the composer while files are dragged over it: the whole of it takes them.
fn drop_target(k: &Kit) -> El {
    let c = &k.c;
    col()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .gap(space::SM)
        .radius(k.radius.lg)
        .fill(k.alpha(c.bg_accent, 0.12))
        .border(2.0, c.border_focus)
        .a11y_hidden()
        .child(icon(&icons::PAPERCLIP, 24.0).color(c.icon_accent))
        .child(text("Drop to Attach").font(k.ty.ui_medium).color(c.text_accent))
}

fn toggle<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let dock = host.dock_mut();
    if dock.expanded() == Some(id) { dock.minimize(id) } else { dock.expand(id) }
}
