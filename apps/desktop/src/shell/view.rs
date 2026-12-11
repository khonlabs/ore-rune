use std::time::Duration;

use ore_feature_accounts as accounts;
use ore_feature_assistant as assistant;
use ore_feature_calendar as calendar;
use ore_feature_composer as composer;
use ore_feature_message_list as message_list;
use ore_feature_outbox as outbox;
use ore_feature_overview as overview;
use ore_feature_reader as reader;
use ore_feature_settings as settings;
use ore_feature_sidebar as sidebar;
use ore_ui::split::DetailSplit;
use ore_ui::surface::{self, LINE};
use ore_ui::{Contrast, Scheme, icons, space, wash, widgets};
use rune::{Cx, El, Icon, Spring, Transition, col, el, row};
use rune_kit::shell::{PaneMotion, SidebarPeek, SidebarToggle, SplitView, Toolbar};
use rune_kit::{Button, ButtonVariant, ControlSize, SegmentedControl};

use super::room::{self, Beside, Room};
use super::{keys, notices, unopened};
use crate::App;
use crate::app::{Half, Mail};

/// The list and the stage beside it never get narrower than this, in points, the stage's the
/// least the reader reads in and what the well it lies in keeps of the page: a window without
/// room for the sidebar beside them folds it away ([`room`]).
pub(super) const LIST_MIN: f32 = 280.0;
pub(super) const STAGE_MIN: f32 = 360.0 + surface::WELL_INSET;

/// The half of the window that shows, in rune-kit's window shell, the composers docked over the
/// foot of the content: sidebar | message list | stage for the mail, the stage a well sunk into
/// the page, lit from its top, that shows the open message or, while none is, the mail at a
/// glance; sidebar | page for the calendar. The assistant's
/// panel, while open, stands on the far side of the mail, the composers docked beside it so both
/// show; in a window too narrow for that it lies over the stage. The toolbar starts with the
/// switch between the halves, then carries the half's own: the button that gets new mail, the
/// chosen messages' actions, the assistant's button and, last and in ink, the one that writes a
/// new message; or the buttons that refresh the calendars and add an event, the calendar's page,
/// and the way to the pages around it.
pub(crate) fn view(s: &App, cx: &mut Cx<App>) -> El {
    // A click presses a button without taking the keyboard, as AppKit's do: the window's keys
    // (e, j, ⌘Z…) keep working after it, and a button that goes with what it did leaves no
    // focus behind to fall into the search field. Fields and lists still take it.
    cx.keyboard_focus_only();
    let scheme = s.theme.scheme(s.choices.appearance.is_dark(cx.system_dark()), Contrast::of(cx));
    let k = &scheme.kit;

    // Dialogs and other layers over the window.
    let mut layer = Vec::new();
    let (content, toolbar) = match s.half {
        Half::Mail => (mail(s, scheme, cx), mail_toolbar(s, scheme)),
        Half::Calendar => (calendar::view(s, scheme, &mut layer), calendar_toolbar(s, scheme, &mut layer)),
    };
    // The notices lie beside the composers in the corner, and under one filling the window.
    let dock = composer::view(s, scheme, &mut layer);
    let width = cx.window_size().0;
    let beside = Beside::of(s, width);
    let (docked, over) = assistant_panel(s, scheme, beside, &mut layer);
    // What the composers and the notices lie over the foot of: the content, without the panel.
    let stage = col()
        .key("stage")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(col().w_full().grow(1.0).min_h(0.0).child(content))
        .children(dock.corner)
        .children(notices::layer(s, scheme));
    let main = col()
        .key("main")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(row().w_full().grow(1.0).min_h(0.0).child(stage).children(docked))
        .children(over)
        .children(dock.full_size);

    let side = match s.half {
        Half::Mail => sidebar::view(s, scheme, Some(sidebar_footer(s, scheme, &mut layer))),
        Half::Calendar => calendar::sidebar::view(s, scheme, calendar_footer(s, scheme)),
    };
    let window = SplitView::new(main);
    let window = match Room::of(width, s.sidebar.min_width(), beside) {
        Room::Docked(most) => window.sidebar(&room::docked(&s.sidebar, most), |s: &mut App| &mut s.sidebar, side),
        Room::Over => window.sidebar(&room::floating(s), |s: &mut App| &mut s.floating_sidebar, side),
    };
    let window = window
        .toolbar(toolbar)
        .titlebar_inset(cx.titlebar_inset())
        .frame_inset(space::FRAME_INSET)
        .toolbar_in_panel()
        .sidebar_padding(space::MD, space::SM)
        // Past the traffic lights whether the sidebar is open or closed, so it stays under the
        // pointer to undo what it just did.
        .sidebar_toggle(
            SidebarToggle::new().size(ControlSize::Large).past_lights(space::MD).edge(space::MD).gap(space::XS),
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
        .build(k)
        .on_layout(|s: &mut App, rect: [f32; 4]| s.window_width = rect[2]);

    reader::overlays(s, scheme, &mut layer);
    if s.half == Half::Calendar {
        calendar::overlays(s, scheme, &mut layer);
    }
    composer::overlays(s, scheme, &mut layer);
    outbox::overlays(s, scheme, &mut layer);
    settings::overlay(s, scheme, &mut layer);
    // Over Settings, which opens it too.
    accounts::overlay(s, scheme, &mut layer);
    unopened::dialog(s, scheme, &mut layer);
    rune_kit::root(window, layer)
}

/// The assistant's panel as `beside` says it shows: docked, behind the line between it and the
/// reader, or over the reader, lifted off it; each none while the other is. Its menus go into
/// `layer`.
fn assistant_panel(s: &App, scheme: &Scheme, beside: Beside, layer: &mut Vec<El>) -> (Option<El>, Option<El>) {
    let k = &scheme.kit;
    let panel = match beside {
        Beside::Hidden => None,
        Beside::Docked | Beside::Over => assistant::view(s, scheme, layer),
    };
    let Some(panel) = panel else { return (None, None) };
    match beside {
        Beside::Over => {
            let lifted = panel.fill(k.c.bg_base).border(LINE, k.c.border_muted).radius(k.radius.lg);
            let over = k.elevate(lifted, &k.elevation.floating).pin(None, Some(0.0), Some(0.0), Some(0.0));
            (None, Some(over))
        }
        Beside::Hidden | Beside::Docked => {
            let line = el().key("assistant-line").w(LINE).h_full().fill(k.c.border_muted).a11y_hidden();
            (Some(row().key("assistant-dock").h_full().min_h(0.0).child(line).child(panel)), None)
        }
    }
}

/// The mail's half: the list and the stage beside it, or what stands in their place.
fn mail(s: &App, scheme: &Scheme, cx: &Cx<App>) -> El {
    let k = &scheme.kit;
    match &s.mail {
        // Before any account, the window says how to add one.
        Mail::Open if s.store.accounts().is_empty() => accounts::welcome(s, scheme),
        Mail::Open => {
            DetailSplit::new("list-reader", s.list_ratio, message_list::view(s, scheme), stage(s, scheme, cx))
                .min_widths(LIST_MIN, STAGE_MIN)
                .label("Resize message list")
                .on_change(|s: &mut App, ratio| s.list_ratio = ratio)
                .build()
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

/// What stands beside the list, on a well sunk into the page with the wash along its top: the
/// chosen messages in the reader, or, while none is chosen, the open scope at a glance, so the
/// stage is never an empty one. The page shows round the well at the window's side and its foot.
fn stage(s: &App, scheme: &Scheme, cx: &Cx<App>) -> El {
    // A message opens at once, as fast as it was chosen; closed, the overview fades up in its
    // place, and neither ever lies over the other.
    let shown = reader::view(s, scheme).unwrap_or_else(|| overview::view(s, scheme).transition(Transition::opacity()));
    // Under what the stage shows, which paints over it and takes the presses.
    let wash = wash::view(scheme, cx).map(|wash| wash.pin(Some(0.0), Some(0.0), Some(0.0), None));
    let stage = el().key("well").w_full().h_full().child_exit(Transition::none()).children(wash).child(shown);
    let well = surface::well(&scheme.kit, stage);
    el().w_full().h_full().pr(surface::WELL_INSET).pb(surface::WELL_INSET).child(well)
}

/// The mail's toolbar: the button that gets new mail, the chosen messages' actions, the button
/// that opens the assistant, once the person chose a provider, and last the one that writes a new
/// message, the window's one button in ink.
fn mail_toolbar(s: &App, scheme: &Scheme) -> Toolbar {
    let mut toolbar =
        Toolbar::new().leading(halves(s, scheme)).leading(get_mail(s, scheme)).trailing(reader::actions(s, scheme));
    if let Some(button) = assistant::button(s, scheme, keys::ASSISTANT.hint(s.choices.single_keys)) {
        toolbar = toolbar.trailing(button);
    }
    toolbar.trailing(new_message(s, scheme))
}

/// The calendar's toolbar: the buttons that refresh the calendars, which stands where the mail's
/// Get Mail does, and add an event, the page it
/// shows, which opens Go to Date…'s month in `layer`, then the way to the pages around it and the
/// views. The search field heads the calendar's sidebar.
fn calendar_toolbar(s: &App, scheme: &Scheme, layer: &mut Vec<El>) -> Toolbar {
    Toolbar::new()
        .leading(halves(s, scheme))
        .leading(calendar::refresh_button(s, scheme))
        .leading(calendar::new_event_button(s, scheme, s.choices.single_keys))
        .leading(calendar::heading(s, scheme, layer))
        .trailing(calendar::navigation(s, scheme, toolbar_spare(), layer))
}

/// What the toolbar had to spare beyond what it holds as it was last laid out: how wide the
/// rune-kit `Toolbar`'s spacer between its sides stood. None to spare before its first layout.
fn toolbar_spare() -> f32 {
    rune::memo::layout_in_with("toolbar", "spacer", |rect| rect[2]).unwrap_or(0.0)
}

/// Mail | Calendar as symbols, the switch between the window's halves: first in the toolbar, so
/// it stays in one place whichever half shows.
fn halves(s: &App, scheme: &Scheme) -> El {
    let items = Half::ALL.map(|half| (half.title(), half_icon(half)));
    let shown = Half::ALL.iter().position(|&half| half == s.half);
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
    let icons = row().gap(space::XS).child(accounts::button::<App>(scheme)).child(settings::button::<App>(scheme));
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

/// The button that writes a new message, from the first account: what the window is for, so its
/// one button in ink, named in words. Off while there is no account to write from.
fn new_message(s: &App, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let mut button = Button::new("New Message")
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Large)
        .leading_with(|ink| rune::icon(&icons::COMPOSE, space::MD).color(ink))
        .help("New Message")
        .disabled(!s.can_write())
        .on_press(|s: &mut App| {
            s.new_message();
        });
    if let Some(hint) = keys::NEW_MESSAGE.hint(s.choices.single_keys) {
        button = button.shortcut(hint);
    }
    button.build(k).key("new-message")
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
    if let Some(hint) = keys::GET_MAIL.hint(s.choices.single_keys) {
        button = button.shortcut(hint);
    }
    button.build(k).key("get-mail")
}

#[cfg(test)]
mod tests;
