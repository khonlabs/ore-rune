//! The panes the tab that shows doesn't have side by side: those it can have besides, from a menu in
//! the top bar, and those put away, a pill each there, to call back.

use ore_ui::{Scheme, icons, space};
use rune::{El, Icon, row, text};
use rune_kit::{Kit, Menu, MenuItem};

use crate::strip::small;
use crate::{Fit, PaneId, Shows, WorkspaceHost};

/// How wide a pill for a pane put away gets.
const PILL: f32 = 16.0 * space::GRID;

/// A pane the person can have beside what the tab shows.
pub struct Addition {
    pub shows: Shows,
    pub title: &'static str,
    pub glyph: &'static Icon,
    /// How the key that opens it reads.
    pub hint: Option<String>,
}

/// The button that opens another pane in the tab that shows, off while there is none to open, and
/// its menu of `panes` in `layer`.
pub fn button<H: WorkspaceHost>(host: &H, panes: Vec<Addition>, k: &Kit, layer: &mut Vec<El>) -> El {
    let open = host.workspace().adding && !panes.is_empty();
    let button = small(&icons::ADD_PANE, "Add Pane", None)
        .disabled(panes.is_empty())
        .on_press(move |host: &mut H| host.workspace_mut().adding = !open)
        .build(k)
        .key("add-pane");
    let menu = Menu::new("add-pane-menu")
        .label("Add Pane")
        .trigger(button)
        .open(open)
        .on_close(|host: &mut H| host.workspace_mut().adding = false);
    let items = panes.into_iter().map(|Addition { shows, title, glyph, hint }| {
        let item =
            MenuItem::new(title).key(format!("add-{}", name(shows))).icon(glyph).on_select(move |host: &mut H| {
                host.workspace_mut().adding = false;
                host.open_pane(shows);
            });
        match hint {
            Some(hint) => item.shortcut(hint),
            None => item,
        }
    });
    items.fold(menu, Menu::item).build(k, layer)
}

/// The name the item that opens a pane of `shows` goes by.
fn name(shows: Shows) -> &'static str {
    match shows {
        Shows::List => "list",
        Shows::Page => "page",
        Shows::Chat => "chat",
        Shows::Calendar => "calendar",
    }
}

/// The panes of the tab that shows that `fit` has away, a pill each: one comes back with a press.
pub fn away<H: WorkspaceHost>(host: &H, fit: &Fit, scheme: &Scheme) -> Vec<El> {
    let tab = host.workspace().tab();
    let panes = fit.away.iter().filter_map(|&id| tab.pane(id));
    panes.map(|pane| pill(host, pane.id, pane.shows, scheme)).collect()
}

fn pill<H: WorkspaceHost>(host: &H, id: PaneId, shows: Shows, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let face = host.face(shows, scheme);
    let height = k.text_size(28.0);
    row()
        .key(id.key("pill"))
        .h(height)
        .max_w(PILL)
        .min_w(0.0)
        .shrink()
        .px(space::SM)
        .gap(space::SM)
        .center_y()
        .radius(k.radius.sm)
        .continuous_corners()
        .border(1.0, k.c.border_muted)
        .hover(k.c.hover)
        .role("button")
        .label(format!("Show {}", face.title))
        .help(format!("Show {}", face.title))
        .child(face.mark)
        .child(text(face.title).font(k.ty.ui_compact).color(k.c.text_muted).truncate().shrink().min_w(0.0))
        .on_press(move |host: &mut H| host.workspace_mut().use_pane(id))
}
