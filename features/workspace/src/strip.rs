//! The tabs across the top of the window.

use ore_ui::{Scheme, icons, space};
use rune::El;
use rune_kit::shell::{TabItem, TabOrientation, TabOverflow, TabStrip};
use rune_kit::{ControlSize, IconButton, IconButtonVariant};

use crate::{TabId, WorkspaceHost};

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
        TabItem::new(tab.id.name(), face.title).avatar(face.mark).closable(!alone)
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

/// Does `act` to the tab called `name` in the strip, if it is still open.
fn with_tab<H: WorkspaceHost>(host: &mut H, name: &str, act: impl FnOnce(&mut H, TabId)) {
    if let Some(id) = host.workspace().tabs().iter().map(|tab| tab.id).find(|id| id.name() == name) {
        act(host, id);
    }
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
