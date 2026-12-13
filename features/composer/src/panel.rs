//! The dock and each composer in it: a title bar that minimizes, resizes and closes the composer,
//! and while it is expanded its fields, its files and its actions. Files dropped on a composer
//! attach to it.

use ore_ui::{Scheme, icons, space, widgets};
use rune::{El, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Loader, Menu, MenuItem, State};

use crate::dock::{Composer, ComposerId, Dock};
use crate::leaving::{ask_to_discard, close, send};
use crate::writing::{Place, Writing};
use crate::{ComposerHost, Layers, assist, enclosed, fields, files, formatting, keys, scheduling};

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
/// The width of the button that lists the minimized composers that don't fit: "99 More" and its
/// chevron.
const MORE_WIDTH: f32 = 14.0 * space::GRID;

/// The dock's layers: the composers in the corner and, while one fills the window, the dimming
/// behind it and that one. Nothing while no composer is open.
pub(crate) fn dock<H: ComposerHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> Layers {
    let dock = host.dock();
    let k = &scheme.kit;
    let expanded = dock.expanded();
    let full = expanded.filter(|_| dock.is_full_size());
    let fit = fit(dock);
    let mut corner: Vec<El> = Vec::new();
    if !fit.more.is_empty() {
        corner.push(more::<H>(dock, &fit.more, k, layer));
    }
    corner.extend(fit.shown.iter().map(|composer| panel(host, composer, Some(composer.id) == expanded, scheme, layer)));
    // Across the window's foot and up to its top, so a composer fits in the room there is; it
    // takes the pointer only where a composer is. How wide it is says how many fit.
    let corner = (!corner.is_empty()).then(|| {
        let edge = Some(EDGE);
        row()
            .key("composer-dock")
            .pin(edge, edge, edge, edge)
            .justify_end()
            .items_end()
            .gap(GAP)
            .children(corner)
            .on_layout(|host: &mut H, [_, _, width, _]: [f32; 4]| host.dock_mut().laid_out(width))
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
    let fit = fit(dock);
    let shown = fit
        .shown
        .iter()
        .map(|composer| if Some(composer.id) == dock.expanded() { EXPANDED.0 } else { MINIMIZED_WIDTH });
    let widths: Vec<f32> = shown.chain((!fit.more.is_empty()).then_some(MORE_WIDTH)).collect();
    if widths.is_empty() {
        return 0.0;
    }
    let wanted = widths.iter().sum::<f32>() + GAP * (widths.len() - 1) as f32;
    EDGE + dock.room().map_or(wanted, |room| wanted.min(room))
}

/// The composers in the corner, as they fit in its room.
struct Fit<'a> {
    /// Those that show, oldest first.
    shown: Vec<&'a Composer>,
    /// The minimized ones that don't fit, oldest first: the button at the leading end lists them.
    more: Vec<&'a Composer>,
}

/// How the composers in the corner fit in its room: the expanded one at its own width while the
/// room allows, as it is the one being written, beside as many minimized ones as fit squeezed to
/// their narrowest; the oldest of the rest give way to the button that lists them. All show before
/// the corner is first laid out.
fn fit(dock: &Dock) -> Fit<'_> {
    let full = dock.expanded().filter(|_| dock.is_full_size());
    let expanded = dock.expanded().filter(|_| !dock.is_full_size());
    let corner: Vec<&Composer> = dock.composers().iter().filter(|composer| Some(composer.id) != full).collect();
    let minimized = corner.iter().filter(|composer| Some(composer.id) != expanded).count();
    let mut giving_way = dock.room().map_or(0, |room| giving_way(minimized, expanded.is_some(), room));
    let (mut shown, mut more) = (Vec::new(), Vec::new());
    for composer in corner {
        if giving_way > 0 && Some(composer.id) != expanded {
            more.push(composer);
            giving_way -= 1;
        } else {
            shown.push(composer);
        }
    }
    Fit { shown, more }
}

/// How many of `minimized` composers give way to the button that lists them, for the corner to fit
/// in `room` points, beside the expanded one when there is one: none while all fit squeezed to
/// their narrowest.
fn giving_way(minimized: usize, expanded: bool, room: f32) -> usize {
    let expanded_width = if expanded { EXPANDED.0.min(room).max(MINIMIZED_WIDTH) } else { 0.0 };
    let needs = |shown: usize, more: bool| {
        let parts =
            [(shown, MINIMIZED_MIN_WIDTH), (usize::from(expanded), expanded_width), (usize::from(more), MORE_WIDTH)];
        let count: usize = parts.iter().map(|&(count, _)| count).sum();
        parts.iter().map(|&(count, width)| count as f32 * width).sum::<f32>() + GAP * count.saturating_sub(1) as f32
    };
    if needs(minimized, false) <= room {
        return 0;
    }
    (0..minimized).rev().find(|&shown| needs(shown, true) <= room).map_or(minimized, |shown| minimized - shown)
}

/// The button at the corner's leading end that lists `more`, the minimized composers that don't
/// fit, oldest first: picking one expands it.
fn more<H: ComposerHost>(dock: &Dock, more: &[&Composer], k: &Kit, layer: &mut Vec<El>) -> El {
    let c = &k.c;
    let open = dock.is_listing_more();
    let button = Button::new(format!("{} More", more.len()))
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Large)
        .trailing(icon(k.glyph.chevron_up, 16.0).color(c.icon_muted))
        .help("Messages That Don’t Fit")
        .on_press(move |host: &mut H| host.dock_mut().list_more(!open))
        .build(k)
        .w_full()
        .key("composer-more");
    let panel = row()
        .w(MORE_WIDTH)
        .fill(c.layer_01)
        .radius(k.radius.lg)
        .clip_rounded(k.radius.lg)
        .border(1.0, c.border_muted)
        .child(button);
    let menu = Menu::new("composer-more-menu")
        .label("Messages That Don’t Fit")
        .trigger(k.elevate(panel, &k.elevation.floating))
        .open(open)
        .on_close(|host: &mut H| host.dock_mut().list_more(false));
    let items = more.iter().map(|composer| {
        let id = composer.id;
        MenuItem::new(composer.title()).key(id.key("more")).on_select(move |host: &mut H| host.dock_mut().expand(id))
    });
    items.fold(menu, Menu::item).build(k, layer)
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
                        .child(fields::body::<H>(host, id, writing, scheme))
                        .children(enclosed::view(host, id, writing, scheme)),
                )
                .children(files::chips::<H>(id, writing, scheme))
                .children(formatting::bar(host, id, writing, k, layer))
                .children(assist::bar(host, id, writing, k, layer))
                .child(actions::<H>(host, id, writing, k, layer)),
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
            files::expect(host, id, paths.to_vec(), Place::Files);
        })
        .on_drop_hover(move |host: &mut H, over: bool, _: &mut Tx| {
            if let Some(composer) = host.dock_mut().composer_mut(id) {
                composer.dropping = over;
            }
        });
    if dropping { panel.child(widgets::drop_target(k, &icons::PAPERCLIP, "Drop to Attach")) } else { panel }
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

fn toggle<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let dock = host.dock_mut();
    if dock.expanded() == Some(id) { dock.minimize(id) } else { dock.expand(id) }
}

#[cfg(test)]
mod tests;
