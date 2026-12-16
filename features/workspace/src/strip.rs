//! The tabs across the top of the window, and the ways through the one that shows: back and
//! forward along where it has been.

use ore_ui::{Scheme, icons, space};
use rune::{El, row};
use rune_kit::shell::{TabItem, TabOrientation, TabOverflow, TabStrip};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit};

use crate::{Shows, Tab, TabId, Way, WorkspaceHost};

/// The strip's key: the tab called `id` in it is `t-{id}`.
const STRIP: &str = "tabs";
/// How wide a tab is where there is room, and the narrowest it gets before the strip scrolls. All
/// are as wide as each other whatever they say, so the tabs after one hold still as it turns from
/// message to message.
const TAB: f32 = 32.0 * space::GRID;
const TAB_LEAST: f32 = 9.0 * space::GRID;
const TAB_HEIGHT: f32 = 28.0;
/// How far the tabs fade out past the strip's ends while it scrolls.
const FADE: f32 = space::LG;

/// The tabs, taking the room they are given, and after them the button that opens another.
/// `hint` is how the key that does reads.
pub fn strip<H: WorkspaceHost>(host: &H, scheme: &Scheme, hint: Option<String>) -> El {
    let k = &scheme.kit;
    let workspace = host.workspace();
    let alone = workspace.tabs().len() == 1;
    let tabs = workspace.tabs().iter().map(|tab| {
        let face = host.tab_face(tab, scheme);
        // Closing the last tab leaves home: there is nothing to close once it is.
        let closable = !(alone && is_home(tab));
        TabItem::new(tab.id.name(), face.title).avatar(face.mark).closable(closable)
    });
    let shown = workspace.tab().id.name();
    let another = small(&icons::ADD, "New Tab", hint).on_press(|host: &mut H| host.new_tab()).build(k).key("new-tab");
    TabStrip::new(STRIP, TabOrientation::Horizontal)
        .tabs(tabs)
        .active(Some(&shown))
        .viewport_width(rune::memo::layout_with(STRIP, |rect| rect[2]))
        .overflow(TabOverflow::ShrinkThenScroll {
            min_width: TAB_LEAST,
            max_width: TAB,
            pinned_width: TAB_HEIGHT,
            fade_width: FADE,
        })
        .row_height(TAB_HEIGHT)
        .gap(space::XS)
        .label("Tabs")
        .trailing_action(another)
        .drag_state(&workspace.dragging, |host: &mut H| &mut host.workspace_mut().dragging)
        .on_select(|host: &mut H, name, _| with_tab(host, name, H::show_tab))
        .on_close(|host: &mut H, name, _| with_tab(host, name, H::close_tab))
        .on_reorder(|host: &mut H, moved, _| host.workspace_mut().move_tab(moved.from, moved.to))
        .build(&scheme.tabs)
}

/// Whether `tab` is home and nothing else: the page with no message open in it.
fn is_home(tab: &Tab) -> bool {
    matches!(tab.panes(), [pane] if pane.shows == Shows::Page)
}

/// Does `act` to the tab called `name` in the strip, if it is still open.
fn with_tab<H: WorkspaceHost>(host: &mut H, name: &str, act: impl FnOnce(&mut H, TabId)) {
    if let Some(id) = host.workspace().tabs().iter().map(|tab| tab.id).find(|id| id.name() == name) {
        act(host, id);
    }
}

/// Back and forward along where the tab that shows has been.
pub fn ways<H: WorkspaceHost>(host: &H, k: &Kit, hints: [Option<String>; 2]) -> El {
    let [back, forward] = hints;
    let way = |glyph, label, hint, way: Way| {
        small(glyph, label, hint).disabled(!host.workspace().can_go(way)).on_press(move |host: &mut H| host.go(way))
    };
    row()
        .key("ways")
        .center_y()
        .child(way(&icons::PREVIOUS, "Back", back, Way::Back).build(k).key("back"))
        .child(way(&icons::NEXT, "Forward", forward, Way::Forward).build(k).key("forward"))
}

/// A quiet button that is only `glyph`, as the window's bars have them.
pub(crate) fn small(glyph: &'static rune::Icon, label: &str, hint: Option<String>) -> IconButton {
    let button = IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Regular)
        .label(label)
        .help(label);
    match hint {
        Some(hint) => button.shortcut(hint),
        None => button,
    }
}
