//! The panes of the tab that shows. One alone lies on the window itself, as a page in a browser
//! does. Several stand side by side under a bar each: the grip that carries the pane past its
//! neighbours, what it is, what its content puts there, and the buttons that put it away and close
//! it. Set apart, each is in a frame of its own; joined, they are of one surface with the window, a
//! line between every two. One alone has those two buttons as well while others of its tab are
//! away, as it is one of several still. The list stands in its frame by itself too, for a message
//! to open beside it ([`Fit::alone`]).

use ore_ui::panes::{Panes, Spec};
use ore_ui::surface::{self, LINE};
use ore_ui::{PaneStyle, Scheme, icons, space};
use rune::{El, PointerButton, PointerEvent, Transition, Tx, col, el, icon, row, text};

use crate::strip::small;
use crate::{Fit, Pane, PaneId, Stand, WorkspaceHost};

/// The row of panes, one to a tab: each pane's slot is keyed by its own name.
const ROW: &str = "panes";
/// How tall the bar over a pane is.
const BAR: f32 = 5.0 * space::GRID;

/// The panes `fit` shows of the tab that shows, their menus in `layer`.
pub fn panes<H: WorkspaceHost>(host: &H, fit: &Fit, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let tab = host.workspace().tab();
    let shown: Vec<&Pane> = fit.shown.iter().filter_map(|&id| tab.pane(id)).collect();
    let specs = shown.iter().map(|pane| Spec {
        key: pane.id.key("slot"),
        share: tab.span(pane),
        least: pane.shows.least(),
        joined: pane.joined,
    });
    let row = Panes::new(ROW, tab.id.name(), specs.collect(), scheme.panes.seam(&scheme.kit));
    let several = shown.len() > 1;
    // Set apart, each has a surface of its own; else what it shows lies on the window's.
    let framed = scheme.panes == PaneStyle::Separate && !fit.alone;
    let on_window = (!framed).then(|| scheme.on_window());
    let page = on_window.as_ref().unwrap_or(scheme);
    let contents = shown.iter().enumerate().map(|(index, pane)| {
        let grip = several.then(|| {
            let ids = fit.shown.clone();
            let handle = handle(pane.id, scheme);
            row.grip(
                index,
                handle,
                |host: &mut H| &mut host.workspace_mut().carry,
                move |host: &mut H, from, to| {
                    host.workspace_mut().move_pane(ids[from], ids[to]);
                },
            )
        });
        // What it showed before goes at once, never lying over what comes in its place.
        let body = el().key(pane.id.key("body")).w_full().grow(1.0).min_h(0.0).child_exit(Transition::none());
        let body = body.child(host.body(pane.shows, page, layer));
        let filled = col().children(bar(host, pane, grip, fit.alone, scheme, layer)).child(body);
        let filled = filled.key(pane.id.key("pane")).role("region").label(host.face(pane.shows, scheme).title);
        in_use(host, pane.id, if framed { surface::pane(&scheme.kit, filled) } else { filled })
    });
    let contents = contents.collect();
    let ids = fit.shown.clone();
    row.build(host.workspace().carry, contents, scheme.kit.c.icon_faint, move |host: &mut H, shares| {
        let shares: Vec<(PaneId, f32)> = ids.iter().copied().zip(shares.iter().copied()).collect();
        host.workspace_mut().share(&shares);
    })
}

/// The bar over `pane`, led by its `grip` where it has neighbours. One `alone` has a bar only for its
/// name, what its content puts there, or the way past it to the others of its tab, and no line under
/// it. Its buttons keep their width; where there isn't room for all of it, its name is cut short.
fn bar<H: WorkspaceHost>(
    host: &H,
    pane: &Pane,
    grip: Option<El>,
    alone: bool,
    scheme: &Scheme,
    layer: &mut Vec<El>,
) -> Option<El> {
    let k = &scheme.kit;
    let (id, shows) = (pane.id, pane.shows);
    let tools = host.tools(shows, scheme, layer);
    let face = host.face(shows, scheme);
    let one_of_several = host.workspace().tab().panes().count() > 1;
    if !one_of_several && tools.is_none() && !face.named {
        return None;
    }
    let name = face.named.then(|| {
        let title = text(face.title).key(id.key("title")).font(k.ty.ui_medium).color(k.c.text_base);
        let title = title.role("heading").truncate().shrink().min_w(0.0);
        // In what the title leaves, so the title is cut short only once there is no room for it alone.
        let detail = face.detail.map(|detail| {
            let detail = text(detail).key(id.key("detail")).font(k.ty.small).color(k.c.text_muted);
            row().grow(1.0).min_w(0.0).child(detail.truncate().shrink().min_w(0.0))
        });
        // Its own whether a grip comes before it or not.
        let name = row().key(id.key("name")).gap(space::SM).center_y().grow(1.0).min_w(0.0);
        let name = name.transition(Transition::opacity());
        name.child(face.mark).child(title).children(detail)
    });
    let tools = row().key(id.key("tools")).center_y().justify_end().children(tools);
    let tools = if name.is_some() { tools } else { tools.grow(1.0).min_w(0.0) };
    // With no grip before it, its name stands as far in as what is under it; its own buttons at the
    // pane's edge.
    let start = if grip.is_some() { space::XS } else { space::MD };
    let end = if one_of_several { space::XS } else { space::MD };
    let mut bar = row()
        .key(id.key("bar"))
        .w_full()
        .h(BAR)
        .pl(start)
        .pr(end)
        .gap(space::XS)
        .center_y()
        .children(grip)
        .children(name)
        .child(tools);
    if !alone {
        bar = bar.border_sides([0.0, 0.0, LINE, 0.0], surface::hairline(k));
    }
    if one_of_several {
        // The last one open stays: there is nothing to see in its place.
        let others = host.workspace().tab().panes().any(|other| other.id != id && other.stand == Stand::Open);
        let away = small(&icons::MINIMIZE, "Minimize", None)
            .on_press(move |host: &mut H| host.workspace_mut().minimize(id))
            .build(k)
            .key(id.key("minimize"));
        let close = small(&icons::CLOSE, "Close", None)
            .on_press(move |host: &mut H| host.close_pane(shows))
            .build(k)
            .key(id.key("close"));
        bar = bar.children(others.then_some(away)).child(close);
    }
    Some(bar)
}

/// What carries pane `id` along the row.
fn handle(id: PaneId, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    row()
        .key(id.key("grip"))
        .size(space::LG, space::LG)
        .center()
        .label("Move Pane")
        .help("Drag to move")
        .child(icon(&icons::GRIP, space::MD).color(k.c.icon_faint))
}

/// `pane`, used by the keyboard coming into it, by Tab say, and by a press anywhere on it: the
/// window's keys then act on it. What the press is on still takes it.
fn in_use<H: WorkspaceHost>(host: &H, id: PaneId, pane: El) -> El {
    let pane = pane.on_focus_within_change(move |host: &mut H, within, _: &mut Tx| {
        if within {
            host.workspace_mut().use_pane(id);
        }
    });
    let focused = host.workspace().tab().focused().is_some_and(|pane| pane.id == id);
    if focused {
        return pane;
    }
    pane.on_any_press(move |host: &mut H, _: PointerButton, at: PointerEvent, tx: &mut Tx| {
        if (0.0..at.w).contains(&at.x) && (0.0..at.h).contains(&at.y) {
            host.workspace_mut().use_pane(id);
        } else {
            tx.live_only();
        }
    })
}
