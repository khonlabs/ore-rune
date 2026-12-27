use std::time::Duration;

use ore_feature_accounts as accounts;
use ore_feature_assistant as assistant;
use ore_feature_calendar as calendar;
use ore_feature_composer as composer;
use ore_feature_outbox as outbox;
use ore_feature_reader as reader;
use ore_feature_settings as settings;
use ore_feature_sidebar as sidebar;
use ore_feature_workspace::{self as workspace, Addition, Fit, Shows};
use ore_ui::surface::LINE;
use ore_ui::{Contrast, Scheme, icons, space, widgets};
use rune::{Anim, Cx, El, Icon, Spring, col, el, icon, row};
use rune_kit::shell::{PaneMotion, SidebarPeek, SidebarToggle, SplitView, Toolbar};
use rune_kit::{Button, ButtonVariant, ControlSize, SegmentedControl};

use super::room::{self, Room};
use super::{keys, notices, quitting, unopened};
use crate::App;
use crate::app::{Half, Mail};

/// How wide the ring round what has the keys' focus is, and how far off its edge it stands: as the
/// kit's own.
const FOCUS_RING: f32 = 2.0;
const FOCUS_GAP: f32 = 1.0;

/// The window: the top bar over the sidebar and the panes of the tab that shows, the composers
/// docked over the foot of the panes. The bar starts with the switch between the mail and the
/// calendar and the button that gets new mail, then has the tabs where the window works in tabs,
/// the panes put away, the button that opens another beside those that show and, beside mail, the
/// assistant's and, last and in ink, the one that writes a new message. The sidebar is the mail's,
/// or the calendar's while the person is in that. Panes set apart stand on the window's grey;
/// joined, the window is one surface with them, a hairline where the content meets the sidebar and
/// the top bar. The bar is the content's, not the window's: the sidebar runs the window's full
/// height beside both, its line up to the window's top, and the bar's line under it stops there.
pub(crate) fn view(s: &App, cx: &mut Cx<App>) -> El {
    // A click presses a button without taking the keyboard, as AppKit's do: the window's keys
    // (e, j, ⌘Z…) keep working after it, and a button that goes with what it did leaves no
    // focus behind to fall into the search field. Fields and lists still take it.
    cx.keyboard_focus_only();
    // Nor does a composer that goes, sent say, hand it to what stands nearest, a link of the message
    // behind it, for the next Space or Return to press. One in front keeps it among its own.
    if !s.dock.is_in_front() {
        cx.no_focus_rescue();
    }
    let dark = s.choices.appearance.is_dark(cx.system_dark());
    let scheme = s.theme.scheme(dark, Contrast::of(cx), s.choices.panes);
    // What Ore draws itself, such as a message's file, shows the keys' focus as the kit's controls
    // beside it do.
    cx.focus_ring(FOCUS_RING, FOCUS_GAP, scheme.kit.c.border_focus);
    let width = cx.window_size().0;

    // Dialogs and other layers over the window.
    let mut layer = Vec::new();
    let fit = room::fit(s, width);
    let panes = stage(s, &fit, room::is_beside(s, width), scheme, &mut layer);
    // The notices lie beside the composers in the corner, and under one filling the window.
    let dock = composer::view(s, scheme, &mut layer);
    // Under the bar, the shell's edge: nothing round panes set apart, a hairline where joined.
    let stage = col()
        .key("stage")
        .w_full()
        .h_full()
        .min_h(0.0)
        .border_sides([LINE, 0.0, 0.0, 0.0], scheme.shell.c.border_muted)
        .child(panes)
        .children(s.web_pages.next_host().map(reader::taking_in))
        .children(dock.corner)
        .children(notices::layer(s, scheme))
        .children(dock.full_size);
    let side = match s.half() {
        Half::Mail => sidebar::view(s, scheme, Some(sidebar_footer(s, scheme, &mut layer))),
        Half::Calendar => calendar::sidebar::view(s, scheme, calendar_footer(s, scheme), &mut layer),
    };
    // rune-kit's tooltip names a key fixed in the code: none, once the person chose their own.
    let toggle = SidebarToggle::new().size(ControlSize::Regular).past_lights(space::MD).edge(space::MD).gap(space::XS);
    let toggle = if s.keymap.keys(&keys::SIDEBAR) == keys::SIDEBAR.keys { toggle } else { toggle.shortcut("") };
    let split = SplitView::new(stage);
    let split = match Room::in_window(s, width) {
        Room::Docked(most) => split.sidebar(&room::docked(&s.sidebar, most), |s: &mut App| &mut s.sidebar, side),
        Room::Over => split.sidebar(&room::floating(s), |s: &mut App| &mut s.floating_sidebar, side),
    };
    let split = split
        .flat_main(true)
        // The bar in the content's own column, so the sidebar's edge runs beside it too.
        .toolbar_in_panel()
        .toolbar(top_bar(s, &fit, width, scheme, &mut layer))
        .titlebar_inset(cx.titlebar_inset())
        .sidebar_padding(space::SM, space::SM)
        // Past the traffic lights whether the sidebar is open or closed, so it stays under the
        // pointer to undo what it just did.
        .sidebar_toggle(toggle)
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
        .fill(scheme.ground())
        .on_layout(|s: &mut App, rect: [f32; 4]| s.window_width = rect[2]);

    reader::overlays(s, scheme, &mut layer);
    if s.shows_pane(Shows::Calendar) {
        calendar::overlays(s, scheme, &mut layer);
    }
    outbox::overlays(s, scheme, &mut layer);
    settings::overlay(s, scheme, &mut layer);
    // Over Settings, which opens it too.
    accounts::overlay(s, scheme, &mut layer);
    // Quitting has it ask, whatever is open.
    composer::overlays(s, scheme, &mut layer);
    unopened::dialog(s, scheme, &mut layer);
    quitting::dialog(s, scheme, &mut layer);
    // Hover snaps at once across controls, menus and row reveals, without spinning frames on a sweep.
    // Each lies over those laid before it, said outright: while a list in the window has headings that stick,
    // as the message list does, Rune lays every popover over every dialog, a question asked over it too.
    let layer = layer.into_iter().zip(1..).map(|(laid, order)| laid.paint_order(order));
    rune_kit::root(split, layer).hover_motion_within(Anim::INSTANT, Anim::INSTANT)
}

/// The panes of the tab that shows, or what stands in their place before there is mail to show
/// in them. One alone lies on the window; the list, and several set apart, stand off its edges, and
/// off the sidebar where it isn't `beside` them, while joined ones reach them.
fn stage(s: &App, fit: &Fit, beside: bool, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let k = &scheme.kit;
    match &s.mail {
        // Before any account, the window welcomes the person and says how to add one.
        Mail::Open if s.welcomes() => accounts::welcome(s, scheme, s.mark.image()),
        Mail::Open => {
            let panes = workspace::panes(s, fit, scheme, layer);
            let stands_off = if fit.alone { 0.0 } else { scheme.panes.margin() };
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
        Mail::InUse(_) => unopened::in_use(k).key("mail-in-use").role("alert"),
        Mail::Unopened(unopened) | Mail::ConfirmingStartOver(unopened) => {
            unopened::page(unopened, k).key("mail-failed").role("alert")
        }
    }
}

/// The bar across the top of the window, `width` points wide. Over the welcome only the switch
/// between the halves stays: there is no mail yet to get, open in a tab or answer, and the
/// welcome's own button is the window's one.
fn top_bar(s: &App, fit: &Fit, width: f32, scheme: &Scheme, layer: &mut Vec<El>) -> Toolbar {
    let bar = Toolbar::new().leading(halves(s, scheme));
    if s.welcomes() {
        return bar;
    }
    let keyboard = s.keyboard();
    let mut bar = bar.leading(reload(s, scheme));
    if s.has_tabs() {
        let tabs = workspace::strip(s, scheme, keyboard.hint(&keys::NEW_TAB), layer);
        // As wide as it likes: it shrinks to what is left between the two ends.
        bar = bar.center(tabs.w(width));
    }
    let bar = outbox_stand_in(s, width, scheme).into_iter().fold(bar, Toolbar::trailing);
    let bar = workspace::away(s, fit, scheme).into_iter().fold(bar, Toolbar::trailing);
    let bar = bar.trailing(workspace::button(s, additions(s), &scheme.kit, layer));
    if s.half() == Half::Calendar && !s.has_mail() {
        return bar;
    }
    let asks = assistant::button(s, scheme, keyboard.hint(&keys::ASSISTANT));
    asks.into_iter().fold(bar, Toolbar::trailing).trailing(new_message(s, scheme))
}

/// The way to the Outbox while what waits in it would be missed: the mail's sidebar, whose foot has the
/// Outbox, isn't there.
fn outbox_stand_in(s: &App, width: f32, scheme: &Scheme) -> Option<El> {
    let is_in_sidebar = s.half() == Half::Mail && room::is_beside(s, width);
    if is_in_sidebar { None } else { outbox::stand_in(s, &scheme.kit, App::show_outbox) }
}

/// The panes the tab that shows can have beside those it has. The page isn't one to ask for: it
/// comes with the message opened in it.
fn additions(s: &App) -> Vec<Addition> {
    let each = |shows, title, glyph| Addition { shows, title, glyph, hint: None };
    let chat =
        Addition { hint: s.keyboard().hint(&keys::ASSISTANT), ..each(Shows::Chat, "Assistant", &icons::SPARKLES) };
    let every = [
        Some(each(Shows::List, "Message List", &icons::MESSAGE_LIST)),
        assistant::offered(s).then_some(chat),
        Some(each(Shows::Calendar, "Calendar", &icons::CALENDAR)),
    ];
    let lacks = |addition: &Addition| s.workspace.tab().pane_showing(addition.shows).is_none();
    every.into_iter().flatten().filter(lacks).collect()
}

/// Mail | Calendar as symbols, the switch between the window's halves: first in the toolbar, so
/// it stays in one place whichever half shows.
fn halves(s: &App, scheme: &Scheme) -> El {
    let items = Half::ALL.map(|half| (half.title(), half_icon(half)));
    let shown = Half::ALL.iter().position(|&half| half == s.half());
    let mut switch = SegmentedControl::icons_only(&items, shown).label("Show").as_tabs().on_pick(
        |s: &mut App, picked, _: &mut _| {
            if let Some(&half) = Half::ALL.get(picked) {
                s.show_half(half);
            }
        },
    );
    for (i, half) in Half::ALL.into_iter().enumerate() {
        switch = switch.help(i, half.title());
    }
    switch.build(&scheme.kit).key("halves")
}

fn half_icon(half: Half) -> &'static Icon {
    match half {
        Half::Mail => &icons::MAIL,
        Half::Calendar => &icons::CALENDAR,
    }
}

/// The foot of the sidebar: the Outbox while anything waits in it, Restart to Update while a newer
/// Ore waits for the person, then quiet icons: the way to add an account, and the gear that opens
/// Settings.
fn sidebar_footer(s: &App, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let icons = row().gap(space::XS).child(accounts::button::<App>(scheme)).child(settings::button(s, scheme));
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
    let icons = row().gap(space::XS).child(add).child(settings::button(s, scheme));
    col().w_full().gap(space::XS).children(settings::update_button(s, scheme)).child(icons)
}

/// The button that writes a new message, from the first account: what the window is for, so its
/// one button in ink, named in words. Off while there is no account to write from.
fn new_message(s: &App, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let mut button = Button::new("New Message")
        .variant(ButtonVariant::Submit)
        .control_size(ControlSize::Regular)
        .leading_with(|ink| icon(&icons::COMPOSE, space::MD).color(ink))
        .help("New Message")
        .disabled(!s.can_write())
        .on_press(|s: &mut App| {
            s.new_message();
        });
    if let Some(hint) = s.keyboard().hint(&keys::NEW_MESSAGE) {
        button = button.shortcut(hint);
    }
    button.build(k).key("new-message")
}

/// The button that reads what shows anew from its server: the mail, or the calendars while the
/// person is in those.
fn reload(s: &App, scheme: &Scheme) -> El {
    match s.half() {
        Half::Mail => get_mail(s, scheme),
        Half::Calendar => calendar::refresh_button(s, scheme),
    }
}

/// The button that asks every account's server what changed, now: Get Mail, beside the switch
/// between the halves, as it acts on the whole window. Its glyph turns into a loader while a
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
    if let Some(hint) = s.keyboard().hint(&keys::GET_MAIL) {
        button = button.shortcut(hint);
    }
    button.build(k).key("get-mail")
}

#[cfg(test)]
mod tests;
