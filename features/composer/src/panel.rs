//! The dock and each composer in it: a title bar that minimizes, resizes and closes the composer,
//! and while it is expanded its fields, the message and its foot ([`sheet`]).

use ore_ui::{Scheme, icons, space};
use rune::{El, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Menu, MenuItem};

use crate::dock::{Composer, ComposerId, Dock, Seat, Stage};
use crate::leaving::close;
use crate::{ComposerHost, Layers, dropping, fields, files, keys, preparing, sheet};

/// The message's least height in lines: enough to fill a composer in the corner below its
/// fields, so a press anywhere there lands in it.
const BODY_ROWS: usize = 14;

/// An expanded composer's size in the corner, in points.
const EXPANDED: (f32, f32) = (70.0 * space::GRID, 70.0 * space::GRID);
/// A minimized composer's width: its title bar alone.
const MINIMIZED_WIDTH: f32 = 30.0 * space::GRID;
/// The narrowest a minimized composer gets where room is short: its title cut short, its buttons
/// whole.
const MINIMIZED_MIN_WIDTH: f32 = 15.0 * space::GRID;
/// The least height of what is written in, which scrolls: a few lines under its fields. Where the composer is
/// shorter than all it holds, this gives its room up first, down to that, and the files after.
const LEAST_PAGE: f32 = 18.0 * space::GRID;
/// How much sooner that gives its room up than the files do.
const PAGE_YIELDS: f32 = 1000.0;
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
            .on_layout(|host: &mut H, [_, _, width, _]: [f32; 4]| host.dock_mut().room = Some(width))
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
    EDGE + dock.room.map_or(wanted, |room| wanted.min(room))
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
    let corner: Vec<&Composer> =
        dock.composers().iter().filter(|composer| composer.seat == Seat::Corner && Some(composer.id) != full).collect();
    let minimized = corner.iter().filter(|composer| Some(composer.id) != expanded).count();
    let mut giving_way = dock.room.map_or(0, |room| giving_way(minimized, expanded.is_some(), room));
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
    let open = dock.listing_more;
    let button = Button::new(format!("{} More", more.len()))
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Large)
        .trailing(icon(k.glyph.chevron_up, 16.0).color(c.icon_muted))
        .help("Messages That Don’t Fit")
        .on_press(move |host: &mut H| host.dock_mut().listing_more = !open)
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
        .on_close(|host: &mut H| host.dock_mut().listing_more = false);
    let items = more.iter().map(|composer| {
        let id = composer.id;
        MenuItem::new(composer.title())
            .key(id.key("more"))
            .on_select(move |host: &mut H| host.dock_mut().bring_forward(id))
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
            .on_press(move |host: &mut H| host.dock_mut().bring_forward(id))
            .child(el().w_full().h(1.0).fill(c.border_muted));
        panel = match &composer.stage {
            Stage::Writing(writing) => {
                let head = fields::header(host, id, writing, scheme, layer);
                let message = sheet::message(host, id, writing, head, BODY_ROWS, scheme);
                panel
                    .on_key_preview(move |host: &mut H, ev: &rune::KeyEvent, tx: &mut Tx| {
                        keys::on_key(host, id, ev, tx)
                    })
                    .child(message.grow(1.0).shrink_by(PAGE_YIELDS).min_h(LEAST_PAGE).scroll(ScrollSpec::default()))
                    .children(sheet::foot(host, id, writing, scheme, layer))
            }
            Stage::Preparing(preparing) => panel
                .child(preparing::view::<H>(id, composer.opened_for, preparing, BODY_ROWS, k).min_h(0.0))
                .children(files::shelf::view(host, id, scheme)),
        };
    }
    k.elevate(dropping::frame::<H>(panel, id, composer.held, k), &k.elevation.floating)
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

fn toggle<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let dock = host.dock_mut();
    if dock.expanded() == Some(id) { dock.minimize(id) } else { dock.bring_forward(id) }
}

#[cfg(test)]
mod tests;
