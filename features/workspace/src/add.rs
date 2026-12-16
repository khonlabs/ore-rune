//! What is added to the tab that shows, from the button at the top bar's end, and before it the
//! panes put away, a pill each, to call back.

use ore_ui::{Scheme, icons, space};
use rune::{El, Icon, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Menu, MenuItem};

use crate::{Fit, PaneId, Shows, WorkspaceHost};

/// How wide a pill for a pane put away gets.
const PILL: f32 = 16.0 * space::GRID;

/// Something the person can add beside what the tab shows.
pub struct Addition {
    pub what: Adds,
    pub title: &'static str,
    pub glyph: &'static Icon,
    /// How the key that adds it reads.
    pub hint: Option<String>,
    /// Whether it is new enough to say so.
    pub beta: bool,
}

/// What an [`Addition`] adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Adds {
    /// A pane of this, or the one there is.
    Pane(Shows),
    /// A new note in a pane of its own.
    Note,
    /// A new message, written in a pane of its own.
    Message,
    /// The calendar, in a tab of its own.
    Calendar,
}

impl Adds {
    /// The name its item goes by in the menu.
    fn name(self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::Note => "note",
            Self::Calendar | Self::Pane(Shows::Calendar) => "calendar",
            Self::Pane(Shows::List) => "list",
            Self::Pane(Shows::Page) => "page",
            Self::Pane(Shows::Chat) => "chat",
            Self::Pane(Shows::Glance) => "glance",
            Self::Pane(Shows::Autopilot) => "autopilot",
            Self::Pane(Shows::Note(_) | Shows::Draft(_)) => "open",
        }
    }
}

/// The button that adds to the tab that shows, the window's one in ink, and its menu in `layer`:
/// `adding` in groups, a line between every two.
pub fn button<H: WorkspaceHost>(host: &H, adding: Vec<Vec<Addition>>, k: &Kit, layer: &mut Vec<El>) -> El {
    let open = host.workspace().adding;
    let button = Button::new("Add")
        .variant(ButtonVariant::Submit)
        .control_size(ControlSize::Regular)
        .leading_with(|ink| icon(&icons::ADD, space::MD).color(ink))
        .help("Add to This Tab")
        .on_press(move |host: &mut H| host.workspace_mut().adding = !open)
        .build(k)
        .key("add");
    let mut menu = Menu::new("add-menu")
        .label("Add to This Tab")
        .trigger(button)
        .open(open)
        .on_close(|host: &mut H| host.workspace_mut().adding = false);
    for (at, group) in adding.into_iter().enumerate() {
        if at > 0 {
            menu = menu.separator();
        }
        for Addition { what, title, glyph, hint, beta } in group {
            let mut item =
                MenuItem::new(title).key(format!("add-{}", what.name())).icon(glyph).on_select(move |host: &mut H| {
                    host.workspace_mut().adding = false;
                    host.add(what);
                });
            if let Some(hint) = hint {
                item = item.shortcut(hint);
            }
            if beta {
                item = item.badge("Beta");
            }
            menu = menu.item(item);
        }
    }
    menu.build(k, layer)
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
        .radius(height / 2.0)
        .border(1.0, k.c.border_muted)
        .hover(k.c.hover)
        .role("button")
        .label(format!("Show {}", face.title))
        .help(format!("Show {}", face.title))
        .child(face.mark)
        .child(text(face.title).font(k.ty.ui_compact).color(k.c.text_muted).truncate().shrink().min_w(0.0))
        .on_press(move |host: &mut H| host.workspace_mut().use_pane(id))
}
