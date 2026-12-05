use std::time::Duration;

use ore_feature_message_list as message_list;
use ore_feature_reader as reader;
use ore_feature_sidebar as sidebar;
use ore_ui::{space, widgets};
use rune::{Cx, El, Spring, col, el};
use rune_kit::ControlSize;
use rune_kit::shell::{PaneMotion, SidebarPeek, SidebarToggle, SplitPane, SplitView, Toolbar};

use super::{notices, unopened};
use crate::App;
use crate::app::Mail;

/// The list and the reader never get narrower than this, in points.
const LIST_MIN: f32 = 280.0;
const READER_MIN: f32 = 360.0;

/// Sidebar | message list | reader, in rune-kit's window shell. The toolbar carries the open
/// mailbox's name and the reader's actions.
pub(crate) fn view(s: &App, cx: &mut Cx<App>) -> El {
    // A click presses a button without taking the keyboard, as AppKit's do: the window's keys
    // (e, j, ⌘Z…) keep working after it, and a button that goes with what it did leaves no
    // focus behind to fall into the search field. Fields and lists still take it.
    cx.keyboard_focus_only();
    let scheme = s.theme.scheme(cx.system_dark());
    let k = &scheme.kit;

    let content = match &s.mail {
        Mail::Open => SplitPane::horizontal(s.list_ratio, message_list::view(s, scheme), reader::view(s, scheme))
            .key("list-reader")
            .min_sizes(LIST_MIN, READER_MIN)
            .label("Resize message list")
            .on_change(|s: &mut App, ratio| s.list_ratio = ratio)
            .build(k),
        // Mail opens in a moment: the window holds its place rather than say the mailboxes are empty.
        Mail::Opening => el().key("mail-opening").w_full().h_full(),
        Mail::Failed(why) => {
            widgets::empty_state(k, "Your mail couldn’t be opened", why).key("mail-failed").role("alert")
        }
        Mail::Unopened(unopened) | Mail::ConfirmingStartOver(unopened) => {
            unopened::page(unopened, k).key("mail-failed").role("alert")
        }
    };
    let main = col()
        .key("main")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(col().w_full().grow(1.0).min_h(0.0).child(content))
        .children(notices::layer(s, scheme));

    let title = message_list::title(s);
    let toolbar = Toolbar::new().title(title).trailing(reader::actions(s, scheme));

    let window = SplitView::new(main)
        .sidebar(&s.sidebar, |s: &mut App| &mut s.sidebar, sidebar::view(s, scheme))
        .toolbar(toolbar)
        .titlebar_inset(cx.titlebar_inset())
        .frame_inset(space::FRAME_INSET)
        .toolbar_in_panel()
        .sidebar_padding(space::MD, space::SM)
        .sidebar_toggle(
            SidebarToggle::new()
                .size(ControlSize::Large)
                .past_lights(space::MD)
                .edge(space::MD)
                .gap(space::XS)
                .in_header(),
        )
        .pane_motion(PaneMotion::new().spring(Spring::new(0.3, 0.0)).fade_tail(0.15))
        .sidebar_peek(
            SidebarPeek::new()
                .edge(space::MD, Duration::from_millis(40))
                .toggle_delay(Duration::from_millis(80))
                .below(56.0)
                .hold(space::MD, Duration::from_millis(100))
                .spring(Spring::new(0.18, 0.0)),
        )
        .reduced_motion(cx.is_reduced_motion())
        .build(k);

    // Dialogs and other layers over the window.
    let mut layer = Vec::new();
    reader::overlays(s, scheme, &mut layer);
    unopened::dialog(s, scheme, &mut layer);
    rune_kit::root(window, layer)
}
