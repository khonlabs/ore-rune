//! Settings › General › Notifications: which new mail Ore tells of, and whether it alerts before
//! events, in the system's notifications, and, while it does either, what stands in its way: the person
//! turned Ore's notifications off in the system's settings, which Ore opens for them, or the
//! system shows none of Ore's at all.

use ore_core::Platform;
use ore_core::new_mail::Notify;
use rune::{El, Tx, text};
use rune_kit::{Button, Kit, SegmentedControl, Switch};

use crate::{Choice, SettingsHost};
use ore_ui::settings::{setting, setting_with_detail};

/// Whether the system shows Ore's notifications, as the host last heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationAccess {
    /// It does, or will once the person, asked, lets it: Ore asks once it has mail to tell of or
    /// events to alert of.
    Allowed,
    /// The person turned Ore's notifications off, in the system's settings.
    Denied,
    /// It shows none of Ore's, whatever the person chooses.
    Unavailable,
}

/// The section's rows: the two choices, and while either is on, what stands in its way.
pub(crate) fn rows<H: SettingsHost>(host: &H, k: &Kit) -> Vec<El> {
    let choices = host.choices();
    let (new_mail, alerts) = (choices.notify_new_mail.is_on(), choices.event_alerts);
    let mut rows = vec![new_mail_choice::<H>(choices.notify_new_mail, k), alerts_switch::<H>(alerts, k)];
    let platform = Platform::current();
    match host.notification_access().filter(|_| new_mail || alerts) {
        Some(NotificationAccess::Denied) => rows.push(denied::<H>(platform, purpose(new_mail, alerts), k)),
        Some(NotificationAccess::Unavailable) => rows.push(unavailable(platform, k)),
        Some(NotificationAccess::Allowed) | None => {}
    }
    rows
}

/// What the person turns notifications back on for: what of new mail and events is on.
pub(crate) fn purpose(new_mail: bool, alerts: bool) -> &'static str {
    match (new_mail, alerts) {
        (true, true) => "to be told of new mail and alerted before events",
        (false, true) => "to be alerted before events",
        (true, false) | (false, false) => "to be told of new mail",
    }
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

fn new_mail_choice<H: SettingsHost>(chosen: Notify, k: &Kit) -> El {
    let titles = Notify::ALL.map(Notify::title);
    let picked = Notify::ALL.iter().position(|&notify| notify == chosen);
    let control = SegmentedControl::new(&titles, picked)
        .label("Notify about new mail")
        .fit()
        .on_pick(|host: &mut H, picked, _| {
            if let Some(&notify) = Notify::ALL.get(picked) {
                host.make_choice(Choice::NotifyNewMail(notify));
            }
        })
        .build(k)
        .key("settings-notify-new-mail");
    let detail = "A notification for each new message in an inbox, with buttons to mark it read, archive, \
                  trash or reply. Primary leaves out what the other inbox tabs take.";
    setting(k, "Notify about new mail", detail, control)
}

fn alerts_switch<H: SettingsHost>(on: bool, k: &Kit) -> El {
    let control = Switch::new(on)
        .label("Alert before events")
        .hide_label()
        .on_toggle(move |host: &mut H| host.make_choice(Choice::EventAlerts(!on)))
        .build(k)
        .key("settings-event-alerts");
    let detail = "A notification before each event, as its reminders ask, with Join for a video call and \
                  Snooze.";
    setting(k, "Alert before events", detail, control)
}

fn denied<H: SettingsHost>(platform: Platform, purpose: &str, k: &Kit) -> El {
    let Some(settings) = system_settings(platform) else {
        let detail = format!("Allow them in your desktop’s settings {purpose}.");
        return warning(k, "Notifications are off for Ore", &detail, None);
    };
    let detail = format!("Allow them in {settings} {purpose}.");
    let open = Button::new(format!("Open {settings}"))
        .on_press(|host: &mut H, tx: &mut Tx| host.open_notification_settings(tx))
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
