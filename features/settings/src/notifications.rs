//! Settings › General › Notifications: whether Ore tells of new mail in the system's
//! notifications, and, while it does, what stands in its way: the person turned Ore's
//! notifications off in the system's settings, which Ore opens for them, or the system shows
//! none of Ore's at all.

use ore_core::Platform;
use rune::{El, text};
use rune_kit::{Button, Kit, Switch};

use crate::{Choice, SettingsHost};
use ore_ui::settings::{setting, setting_with_detail};

/// Whether the system shows Ore's notifications, as the host last heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationAccess {
    /// It does, or will once the person, asked, lets it: Ore asks once it has mail to tell of.
    Allowed,
    /// The person turned Ore's notifications off, in the system's settings.
    Denied,
    /// It shows none of Ore's, whatever the person chooses.
    Unavailable,
}

/// The section's rows: the switch, and while it is on, what stands in its way.
pub(crate) fn rows<H: SettingsHost>(host: &H, k: &Kit) -> Vec<El> {
    let on = host.choices().notify_new_mail;
    let mut rows = vec![new_mail::<H>(on, k)];
    let platform = Platform::current();
    match host.notification_access().filter(|_| on) {
        Some(NotificationAccess::Denied) => rows.push(denied::<H>(platform, k)),
        Some(NotificationAccess::Unavailable) => rows.push(unavailable(platform, k)),
        Some(NotificationAccess::Allowed) | None => {}
    }
    rows
}

/// What the system calls the settings Ore's notifications are turned back on in, where Ore can
/// open them at its own page.
pub(crate) fn system_settings(platform: Platform) -> Option<&'static str> {
    match platform {
        Platform::Mac => Some("System Settings"),
        Platform::Windows => Some("Settings"),
        Platform::Linux => None,
    }
}

/// Why `platform` shows none of Ore's notifications.
pub(crate) fn why_unavailable(platform: Platform) -> &'static str {
    match platform {
        Platform::Mac => "macOS shows notifications only from Ore installed as an app.",
        Platform::Windows => "Windows didn’t let Ore register for notifications.",
        Platform::Linux => "No notification service answers on this desktop.",
    }
}

fn new_mail<H: SettingsHost>(on: bool, k: &Kit) -> El {
    let control = Switch::new(on)
        .label("Notify about new mail")
        .hide_label()
        .on_toggle(move |host: &mut H| host.make_choice(Choice::NotifyNewMail(!on)))
        .build(k)
        .key("settings-notify-new-mail");
    let detail = "A notification for each new message in an inbox, with buttons to mark it read, archive, \
                  trash or reply.";
    setting(k, "Notify about new mail", detail, control)
}

fn denied<H: SettingsHost>(platform: Platform, k: &Kit) -> El {
    let Some(settings) = system_settings(platform) else {
        let detail = "Allow them in your desktop’s settings to be told of new mail.";
        return warning(k, "Notifications are off for Ore", detail, None);
    };
    let detail = format!("Allow them in {settings} to be told of new mail.");
    let open = Button::new(format!("Open {settings}"))
        .on_press_tx(|host: &mut H, tx| host.open_notification_settings(tx))
        .build(k)
        .key("settings-notifications-open");
    warning(k, "Notifications are off for Ore", &detail, Some(open))
}

fn unavailable(platform: Platform, k: &Kit) -> El {
    warning(k, "Notifications can’t be shown", why_unavailable(platform), None)
}

/// A row saying what stands in the way, in the warning's colour.
fn warning(k: &Kit, name: &str, detail: &str, control: Option<El>) -> El {
    let detail = text(detail).font(k.ty.caption()).color(k.c.warning.fg).wrap().key("settings-notifications-detail");
    setting_with_detail(k, name, detail, control)
}

#[cfg(test)]
mod tests;
