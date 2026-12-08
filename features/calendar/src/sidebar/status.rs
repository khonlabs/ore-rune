//! What an account's address shows of where keeping its calendars in step stands.

use jiff::tz::TimeZone;
use ore_core::sync::Status;
use ore_core::{AccountId, ServerError, Timestamp};
use ore_ui::icons;
use rune::{El, Icon, Transition, el, icon};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, Loader};

use crate::{CalendarHost, when};

/// The mark's side, as the disclosure triangle's beside it.
const SIDE: f32 = 12.0;

/// Seconds a read runs before its loader shows: the quick ones every few minutes mostly end
/// sooner, and so never flash it.
const LOADER_AFTER: f32 = 1.0;

/// The mark beside `account`'s address: a loader while its calendars are read long enough to
/// notice, and a glyph saying why when something holds them back; when that is the person signing
/// in again, the glyph is the way to. None while they are in step. When Ore tries again is said in
/// `zone`, the calendar's.
pub(super) fn mark<H: CalendarHost>(account: AccountId, status: &Status, zone: &TimeZone, k: &Kit) -> Option<El> {
    let c = &k.c;
    let key = format!("calendar-account-{}-status", account.0);
    let (glyph, ink, why): (&Icon, _, String) = match status {
        Status::Updated(_) => return None,
        Status::Checking => {
            let loader = Loader::new().size(SIDE).color(c.icon_faint).build(k);
            let shown = el().key(key).child(loader).help("Reading calendars…");
            return Some(shown.transition(Transition::opacity()).enter_delay(LOADER_AFTER));
        }
        Status::Paused { why: why @ ServerError::SignInRefused(_), until } => {
            (&icons::KEY, c.warning.icon, tried_again(why, *until, zone))
        }
        Status::Paused { why: why @ ServerError::Unavailable(_), until } => {
            (&icons::OFFLINE, c.icon_faint, tried_again(why, *until, zone))
        }
        Status::Paused { why, until } => (&icons::CLOCK, c.icon_faint, tried_again(why, *until, zone)),
        Status::SignedOut => (&icons::KEY, c.warning.icon, ServerError::NoCredentials.to_string()),
        Status::Failed(why) => (&icons::WARNING, c.warning.icon, why.to_string()),
    };
    let glyph = icon(glyph, SIDE).color(ink);
    if !waits_for_sign_in(status) {
        return Some(glyph.key(key).label(why.clone()).help(why));
    }
    let button = IconButton::from_el(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Sign In Again…")
        .help(why)
        .on_press(move |host: &mut H| host.sign_in_again(account))
        .build(k);
    Some(button.key(key))
}

/// Whether the account's calendars wait for the person to sign in again before Ore asks its
/// calendar service anything more.
pub(crate) fn waits_for_sign_in(status: &Status) -> bool {
    matches!(status, Status::SignedOut | Status::Paused { why: ServerError::SignInRefused(_), .. })
}

/// Why the calendars are paused, and when Ore tries again on its own, in `zone`.
fn tried_again(why: &ServerError, until: Timestamp, zone: &TimeZone) -> String {
    format!("{why} Ore tries again at {}.", when::time(until, zone))
}
