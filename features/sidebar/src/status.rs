//! What an account's name shows of where keeping it in step with its server stands.

use ore_core::sync::Status;
use ore_core::{Account, ServerError, Timestamp};
use ore_ui::widgets::CHECK_SHOWS_AFTER;
use ore_ui::{format, icons};
use rune::{El, Icon, Transition, el, icon};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, Loader};

use crate::SidebarHost;

/// The mark's side, as the disclosure triangle's beside it.
const SIDE: f32 = 12.0;

/// The mark beside `account`'s name, keyed `key`: a loader while a check runs long enough to
/// notice, and a glyph saying why when something holds the account back. When that is a password
/// its servers wait for, which Ore keeps, the glyph opens the way to give it again. None while the
/// account is in step.
pub(crate) fn mark<H: SidebarHost>(account: &Account, status: &Status, key: String, k: &Kit) -> Option<El> {
    let c = &k.c;
    let (glyph, ink, why): (&Icon, _, String) = match status {
        Status::Updated(_) => return None,
        Status::Checking => {
            let loader = Loader::new().size(SIDE).color(c.icon_faint).build(k);
            let shown = el().key(key).child(loader).help("Checking for mail…");
            return Some(shown.transition(Transition::opacity()).enter_delay(CHECK_SHOWS_AFTER));
        }
        Status::Paused { why: why @ ServerError::SignInRefused(_), until } => {
            (&icons::KEY, c.warning.icon, tried_again(why, *until))
        }
        Status::Paused { why: why @ ServerError::Unavailable(_), until } => {
            (&icons::OFFLINE, c.icon_faint, tried_again(why, *until))
        }
        Status::Paused { why, until } => (&icons::CLOCK, c.icon_faint, tried_again(why, *until)),
        Status::SignedOut => (&icons::KEY, c.warning.icon, ServerError::NoCredentials.to_string()),
        Status::Failed(why) => (&icons::WARNING, c.warning.icon, why.to_string()),
    };
    let glyph = icon(glyph, SIDE).color(ink);
    let waits_for_password = waits_for_sign_in(status) && account.provider.servers().is_some();
    if !waits_for_password {
        return Some(glyph.key(key).label(why.clone()).help(why));
    }
    let id = account.id;
    let button = IconButton::from_el(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Update Password…")
        .help(why)
        .on_press(move |host: &mut H| host.update_password(id))
        .build(k);
    Some(button.key(key))
}

/// Whether the account's mark asks something of the person: to sign in again, or to look at why
/// it can't be kept in step. One being checked, or out of reach for now, asks nothing.
pub(crate) fn asks(status: &Status) -> bool {
    waits_for_sign_in(status) || matches!(status, Status::Failed(_))
}

/// Whether the account waits for the person to sign in again before Ore asks its servers anything
/// more.
fn waits_for_sign_in(status: &Status) -> bool {
    matches!(status, Status::SignedOut | Status::Paused { why: ServerError::SignInRefused(_), .. })
}

/// Why the account is paused, and when Ore tries again on its own.
fn tried_again(why: &ServerError, until: Timestamp) -> String {
    format!("{why} Ore tries again at {}.", format::time_of_day(until))
}
