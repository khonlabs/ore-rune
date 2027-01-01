//! General: what holds for Ore as an app, on the person's computer: how the window looks, which app
//! opens email links where the system tells, what Ore tells of beyond its window, and which Ore this
//! is and its updates where the copy keeps itself current. Each choice takes effect as it is made.

use ore_core::Platform;
use ore_ui::settings::{Setting, marked, section};
use ore_ui::{PaneStyle, space};
use rune::{El, col};
use rune_kit::Kit;

use crate::{Appearance, Choice, SettingsHost, Spot, mail_app, notifications, updates};

pub(crate) fn view<H: SettingsHost>(host: &H, k: &Kit) -> El {
    let mut told_of = notifications::rows(host, k);
    told_of.extend(unread_badge(host, k));
    let system = host.mail_app().map(|mail_app| section(k, "System", vec![mail_app::view::<H>(mail_app, k)]));
    let updates = host.updates().map(|updates| section(k, "Updates", vec![updates::view::<H>(updates, k)]));
    col()
        .w_full()
        .gap(space::LG)
        .child(section(k, "Appearance", appearance(host, k)))
        .children(system)
        .child(section(k, "Notifications", told_of))
        .children(updates)
}

/// How the window looks: light or dark, how its panes meet, and whether it works in tabs.
fn appearance<H: SettingsHost>(host: &H, k: &Kit) -> Vec<El> {
    let choices = host.choices();
    let theme =
        Setting { key: "settings-appearance", name: "Theme", detail: "Match the system, or always use light or dark." };
    let panes = Setting {
        key: "settings-panes",
        name: "Panes",
        detail: "Set apart on the window, each rounded, or joined edge to edge with a line between.",
    };
    vec![
        theme.picker(k, &Appearance::ALL, Appearance::title, choices.appearance, |host: &mut H, appearance| {
            host.make_choice(Choice::Appearance(appearance));
        }),
        panes.picker(k, &PaneStyle::ALL, PaneStyle::title, choices.panes, |host: &mut H, panes| {
            host.make_choice(Choice::Panes(panes));
        }),
        window_tabs(host, choices.window_tabs, k),
    ]
}

/// Whether the window works in tabs: marked while the person was sent here to turn them off.
fn window_tabs<H: SettingsHost>(host: &H, on: bool, k: &Kit) -> El {
    let tabs = Setting {
        key: "settings-window-tabs",
        name: "Window tabs",
        detail: "Work in tabs across the top of the window, each with panes of its own. Off, the window keeps \
                 the tab you’re in and closes the others.",
    };
    let row = tabs.switch(k, on, |host: &mut H, on| host.make_choice(Choice::WindowTabs(on)));
    let row = row.key(Spot::WindowTabs.key());
    if host.settings().spot() == Some(Spot::WindowTabs) { marked(k, row) } else { row }
}

/// Whether Ore's icon counts the mail unread; none where nothing shows a count on it.
fn unread_badge<H: SettingsHost>(host: &H, k: &Kit) -> Option<El> {
    let badge =
        Setting { key: "settings-unread-badge", name: "Show unread count", detail: badge_detail(Platform::current())? };
    Some(badge.switch(k, host.choices().unread_badge, |host: &mut H, on| host.make_choice(Choice::UnreadBadge(on))))
}

/// What the count on Ore's icon does on `platform`, in its words for where the icon sits; none where
/// nothing shows a count there.
pub(crate) fn badge_detail(platform: Platform) -> Option<&'static str> {
    match platform {
        Platform::Mac => Some("The unread messages of all your inboxes, on Ore’s Dock icon."),
        Platform::Windows => Some("The unread messages of all your inboxes, on Ore’s taskbar button."),
        Platform::Linux => None,
    }
}
