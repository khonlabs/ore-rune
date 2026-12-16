use std::time::Duration;

use ore_feature_accounts as accounts;
use ore_feature_calendar as calendar;
use ore_feature_composer as composer;
use ore_feature_outbox as outbox;
use ore_feature_reader as reader;
use ore_feature_settings as settings;
use ore_feature_sidebar as sidebar;
use ore_feature_workspace::{self as workspace, Addition, Adds, Fit, Shows};
use ore_ui::window::{self, Backdrop, Ground};
use ore_ui::{Contrast, Scheme, icons, motion, space, widgets};
use rune::{Cx, El, Spring, Tx, col, el, row};
use rune_kit::shell::{PaneMotion, SidebarPeek, SidebarToggle, SplitView, Toolbar};
use rune_kit::{ControlSize, IconButton, IconButtonVariant};

use super::room::{self, Room};
use super::{keys, notices, unopened};
use crate::App;
use crate::app::{Half, Mail};

/// The window: the top bar over the sidebar and the panes of the tab that shows. The bar has the
/// sidebar's toggle, the ways back and forward and the button that gets new mail, the tabs, the
/// panes put away, and the button that adds another. The sidebar is the mail's, or the calendar's
/// while the person is in that. Around the panes the window lets a little of the desktop through
/// ([`window::window`]).
pub(crate) fn view(s: &App, cx: &mut Cx<App>) -> El {
    // A click presses a button without taking the keyboard, as AppKit's do: the window's keys
    // (e, j, ⌘Z…) keep working after it, and a button that goes with what it did leaves no
    // focus behind to fall into the search field. Fields and lists still take it.
    cx.keyboard_focus_only();
    let scheme = s.theme.scheme(s.choices.appearance.is_dark(cx.system_dark()), Contrast::of(cx));
    let backdrop = Backdrop::of(cx);
    let width = cx.window_size().0;

    // Dialogs and other layers over the window.
    let mut layer = Vec::new();
    let fit = Fit::of(s.workspace.tab(), room::for_panes(s, width));
    let stage = col()
        .key("stage")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(stage(s, &fit, room::is_beside(s, width), scheme, scheme.ground(backdrop), &mut layer))
        .children(notices::layer(s, scheme));
    let side = match s.half() {
        Half::Mail => sidebar::view(s, scheme, Some(sidebar_footer(s, scheme, &mut layer))),
        Half::Calendar => {
            let calendars = calendar::sidebar::view(s, scheme, calendar_footer(s, scheme), &mut layer);
            let calendars = el().w_full().grow(1.0).min_h(0.0).child(calendars);
            col().w_full().h_full().min_h(0.0).gap(space::SM).child(sidebar::spaces(s, scheme)).child(calendars)
        }
    };
    let split = SplitView::new(stage);
    let split = match Room::in_window(s, width) {
        Room::Docked(most) => split.sidebar(&room::docked(&s.sidebar, most), |s: &mut App| &mut s.sidebar, side),
        Room::Over => split.sidebar(&room::floating(s), |s: &mut App| &mut s.floating_sidebar, side),
    };
    let split = split
        .flat_main(true)
        .toolbar(top_bar(s, &fit, width, scheme, &mut layer))
        .titlebar_inset(cx.titlebar_inset())
        .sidebar_padding(space::SM, space::SM)
        // Past the traffic lights whether the sidebar is open or closed, so it stays under the
        // pointer to undo what it just did.
        .sidebar_toggle(
            SidebarToggle::new().size(ControlSize::Regular).past_lights(space::MD).edge(space::MD).gap(space::XS),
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
        .build(&scheme.shell)
        .fill(rune::Color::TRANSPARENT)
        .on_layout(|s: &mut App, rect: [f32; 4]| s.window_width = rect[2]);

    reader::overlays(s, scheme, &mut layer);
    if s.shows_pane(Shows::Calendar) {
        calendar::overlays(s, scheme, &mut layer);
    }
    composer::overlays(s, scheme, &mut layer);
    outbox::overlays(s, scheme, &mut layer);
    settings::overlay(s, scheme, &mut layer);
    // Over Settings, which opens it too.
    accounts::overlay(s, scheme, &mut layer);
    unopened::dialog(s, scheme, &mut layer);
    rune_kit::root(motion::hovering(window::window(scheme, backdrop, split)), layer)
}

/// The panes of the tab that shows, or what stands in their place before there is mail to show
/// in them. One alone lies on the window; several stand off its edges, and off the sidebar where
/// it isn't `beside` them.
fn stage(s: &App, fit: &Fit, beside: bool, scheme: &Scheme, ground: Ground, layer: &mut Vec<El>) -> El {
    let k = &scheme.kit;
    match &s.mail {
        // Before any account, the window welcomes the person and says how to add one.
        Mail::Open if s.welcomes() => accounts::welcome(s, scheme, s.mark.image()),
        Mail::Open => {
            let panes = workspace::panes(s, fit, scheme, ground, layer);
            let stands_off = if fit.shown.len() > 1 { space::SM } else { 0.0 };
            let before = if beside { 0.0 } else { stands_off };
            // A pane comes in from the edge of this room, never over the sidebar beside it.
            let room = el().w_full().h_full().min_h(0.0).clip_x();
            room.pl(before).pr(stands_off).pb(stands_off).child(panes)
        }
        // Mail opens in a moment: the window holds its place rather than say the mailboxes are empty.
        Mail::Opening(_) => el().key("mail-opening").w_full().h_full(),
        Mail::Failed(why) => {
            widgets::empty_state(k, "Your mail couldn’t be opened", why).key("mail-failed").role("alert")
        }
        Mail::Unopened(unopened) | Mail::ConfirmingStartOver(unopened) => {
            unopened::page(unopened, k).key("mail-failed").role("alert")
        }
    }
}

/// The bar across the top of the window, `width` points wide. Over the welcome it is empty: there
/// is no mail yet to get, go back to or add to, and the welcome's own button is the window's one.
fn top_bar(s: &App, fit: &Fit, width: f32, scheme: &Scheme, layer: &mut Vec<El>) -> Toolbar {
    if s.welcomes() {
        return Toolbar::new();
    }
    let k = &scheme.kit;
    let hint = |keys: ore_ui::keys::Keys| keys.hint(s.choices.single_keys);
    let ways = workspace::ways(s, k, [hint(keys::BACK), hint(keys::FORWARD)]);
    let tabs = workspace::strip(s, scheme, hint(keys::NEW_TAB));
    let mut bar = Toolbar::new()
        .leading(row().center_y().child(ways).child(reload(s, scheme)))
        // As wide as it likes: it shrinks to what is left between the two ends.
        .center(tabs.w(width));
    for pill in workspace::away(s, fit, scheme) {
        bar = bar.trailing(pill);
    }
    bar.trailing(workspace::button(s, additions(s), k, layer))
}

/// What can be added to the tab that shows: something begun, then something there is.
fn additions(s: &App) -> Vec<Vec<Addition>> {
    let hint = |keys: ore_ui::keys::Keys| keys.hint(s.choices.single_keys);
    let add = |what, title, glyph| Addition { what, title, glyph, hint: None, beta: false };
    let begin = vec![
        Addition { hint: hint(keys::NEW_MESSAGE), ..add(Adds::Message, "New Message", &icons::COMPOSE) },
        Addition { hint: hint(keys::ASSISTANT), ..add(Adds::Pane(Shows::Chat), "Chat", &icons::CHAT) },
        add(Adds::Note, "Note", &icons::NOTE),
        Addition { beta: true, ..add(Adds::Pane(Shows::Autopilot), "Autopilot", &icons::AUTOPILOT) },
    ];
    let lacks = |shows| s.workspace.tab().pane_showing(shows).is_none();
    let there = [
        lacks(Shows::List).then(|| add(Adds::Pane(Shows::List), "Message List", &icons::MESSAGE_LIST)),
        lacks(Shows::Page).then(|| add(Adds::Pane(Shows::Page), "Home", &icons::HOME)),
        Some(add(Adds::Pane(Shows::Glance), "At a Glance", &icons::GLANCE)),
        Some(add(Adds::Calendar, "Calendar", &icons::CALENDAR)),
    ];
    vec![begin, there.into_iter().flatten().collect()]
}

/// The foot of the sidebar: the Outbox while anything waits in it, Restart to Update while a newer
/// Ore waits for the person, then quiet icons: the way to add an account, the gear that opens
/// Settings, and apart from them, the glass that searches the mail.
fn sidebar_footer(s: &App, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let icons = row()
        .w_full()
        .gap(space::XS)
        .child(accounts::button::<App>(scheme))
        .child(settings::button::<App>(scheme))
        .child(el().grow(1.0))
        .child(search(s, scheme));
    col()
        .w_full()
        .gap(space::XS)
        .children(outbox::view(s, scheme, layer))
        .children(settings::update_button(s, scheme))
        .child(icons)
}

/// The foot of the calendar's sidebar: Restart to Update while a newer Ore waits for the person,
/// then quiet icons: the way to add a calendar shared with an account, and the gear that opens
/// Settings.
fn calendar_footer(s: &App, scheme: &Scheme) -> El {
    let add = calendar::sidebar::add_calendar::button(s, scheme);
    let icons = row().gap(space::XS).child(add).child(settings::button::<App>(scheme));
    col().w_full().gap(space::XS).children(settings::update_button(s, scheme)).child(icons)
}

/// The button that goes to the list's search, whatever the tab shows.
fn search(s: &App, scheme: &Scheme) -> El {
    let title = keys::Action::Search.title();
    let mut button =
        IconButton::new(&icons::SEARCH).variant(IconButtonVariant::GhostMuted).label(title).help(title).on_press(
            |s: &mut App, tx: &mut Tx| {
                keys::run(s, keys::Action::Search, tx);
            },
        );
    if let Some(hint) = keys::SEARCH.hint(s.choices.single_keys) {
        button = button.shortcut(hint);
    }
    button.build(&scheme.kit).key("sidebar-search")
}

/// The button that reads what shows anew from its server, after the ways back and forward as a
/// browser has its reload: the mail, or the calendars while the person is in those.
fn reload(s: &App, scheme: &Scheme) -> El {
    match s.half() {
        Half::Mail => get_mail(s, scheme),
        Half::Calendar => calendar::refresh_button(s, scheme),
    }
}

/// The button that asks every account's server what changed, now: Get Mail. Its glyph turns into a loader while a
/// check runs long enough to notice, Ore's own every few minutes too. Off while there is no server
/// to ask.
fn get_mail(s: &App, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let title = keys::Action::GetMail.title();
    let mut button = widgets::working_button(k, &icons::REFRESH, s.is_checking_mail())
        .label(title)
        .help(title)
        .disabled(!s.can_get_mail())
        .on_press(|s: &mut App| {
            s.get_mail();
        });
    if let Some(hint) = keys::GET_MAIL.hint(s.choices.single_keys) {
        button = button.shortcut(hint);
    }
    button.build(k).key("get-mail")
}

#[cfg(test)]
mod tests;
