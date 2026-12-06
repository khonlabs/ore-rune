use std::time::Duration;

use ore_feature_accounts as accounts;
use ore_feature_composer as composer;
use ore_feature_message_list as message_list;
use ore_feature_outbox as outbox;
use ore_feature_reader as reader;
use ore_feature_settings as settings;
use ore_feature_sidebar as sidebar;
use ore_ui::{Scheme, icons, space, widgets};
use rune::{Cx, El, Spring, col, el, row};
use rune_kit::shell::{PaneMotion, SidebarPeek, SidebarToggle, SplitPane, SplitView, Toolbar};
use rune_kit::{ControlSize, IconButton, IconButtonVariant};

use super::{keys, notices, unopened};
use crate::App;
use crate::app::Mail;

/// The list and the reader never get narrower than this, in points.
const LIST_MIN: f32 = 280.0;
const READER_MIN: f32 = 360.0;

/// Sidebar | message list | reader, in rune-kit's window shell, the composers docked over the
/// foot of the content. The toolbar carries the button that writes a new message, the open
/// mailbox's name and the reader's actions.
pub(crate) fn view(s: &App, cx: &mut Cx<App>) -> El {
    // A click presses a button without taking the keyboard, as AppKit's do: the window's keys
    // (e, j, ⌘Z…) keep working after it, and a button that goes with what it did leaves no
    // focus behind to fall into the search field. Fields and lists still take it.
    cx.keyboard_focus_only();
    let scheme = s.theme.scheme(s.choices.appearance.is_dark(cx.system_dark()));
    let k = &scheme.kit;

    let content = match &s.mail {
        // Before any account, the window says how to add one.
        Mail::Open if s.store.accounts().is_empty() => accounts::welcome::<App>(scheme),
        Mail::Open => SplitPane::horizontal(s.list_ratio, message_list::view(s, scheme), reader::view(s, scheme))
            .key("list-reader")
            .min_sizes(LIST_MIN, READER_MIN)
            .label("Resize message list")
            .on_change(|s: &mut App, ratio| s.list_ratio = ratio)
            .build(k),
        // Mail opens in a moment: the window holds its place rather than say the mailboxes are empty.
        Mail::Opening(_) => el().key("mail-opening").w_full().h_full(),
        Mail::Failed(why) => {
            widgets::empty_state(k, "Your mail couldn’t be opened", why).key("mail-failed").role("alert")
        }
        Mail::Unopened(unopened) | Mail::ConfirmingStartOver(unopened) => {
            unopened::page(unopened, k).key("mail-failed").role("alert")
        }
    };
    // Dialogs and other layers over the window.
    let mut layer = Vec::new();
    // The notices lie beside the composers in the corner, and under one filling the window.
    let dock = composer::view(s, scheme, &mut layer);
    let main = col()
        .key("main")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(col().w_full().grow(1.0).min_h(0.0).child(content))
        .children(dock.corner)
        .children(notices::layer(s, scheme))
        .children(dock.full_size);

    let title = message_list::title(s);
    let toolbar = Toolbar::new().leading(new_message(s, scheme)).title(title).trailing(reader::actions(s, scheme));

    let footer = sidebar_footer(s, scheme, &mut layer);
    let window = SplitView::new(main)
        .sidebar(&s.sidebar, |s: &mut App| &mut s.sidebar, sidebar::view(s, scheme, Some(footer)))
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

    reader::overlays(s, scheme, &mut layer);
    composer::overlays(s, scheme, &mut layer);
    outbox::overlays(s, scheme, &mut layer);
    settings::overlay(s, scheme, &mut layer);
    // Over Settings, which opens it too.
    accounts::overlay(s, scheme, &mut layer);
    unopened::dialog(s, scheme, &mut layer);
    rune_kit::root(window, layer)
}

/// The foot of the sidebar: the Outbox while anything waits in it, then quiet icons: the way to
/// add an account, and the gear that opens Settings.
fn sidebar_footer(s: &App, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let icons = row().gap(space::XS).child(accounts::button::<App>(scheme)).child(settings::button::<App>(scheme));
    col().w_full().gap(space::XS).children(outbox::view(s, scheme, layer)).child(icons)
}

/// The button that writes a new message, from the first account: off while there is none to write
/// from.
fn new_message(s: &App, scheme: &Scheme) -> El {
    let mut button = IconButton::new(&icons::COMPOSE)
        .variant(IconButtonVariant::GhostMuted)
        .label("New Message")
        .help("New Message")
        .disabled(!s.can_write())
        .on_press(|s: &mut App| {
            s.new_message();
        });
    if let Some(hint) = keys::NEW_MESSAGE.hint(s.choices.single_keys) {
        button = button.shortcut(hint);
    }
    button.build(&scheme.kit).key("new-message")
}
