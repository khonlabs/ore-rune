//! What an account's name shows of where keeping it in step with its server stands.

use ore_core::sync::Status;
use ore_core::{ServerError, Timestamp};
use ore_ui::{format, icons};
use rune::{El, Icon, Transition, el, icon};
use rune_kit::{Kit, Loader};

/// The mark's side, as the disclosure triangle's beside it.
const SIDE: f32 = 12.0;

/// Seconds a check runs before its loader shows: the checks every few minutes mostly end sooner,
/// and so never flash it.
const LOADER_AFTER: f32 = 1.0;

/// The mark beside an account's name, keyed `key`: a loader while a check runs long enough to
/// notice, and a glyph saying why when something holds the account back. None while it is in step.
pub(crate) fn mark(status: &Status, key: String, k: &Kit) -> Option<El> {
    let c = &k.c;
    let (glyph, ink, why): (&Icon, _, String) = match status {
        Status::Updated(_) => return None,
        Status::Checking => {
            let loader = Loader::new().size(SIDE).color(c.icon_faint).build(k);
            let shown = el().key(key).child(loader).help("Checking for mail…");
            return Some(shown.transition(Transition::opacity()).enter_delay(LOADER_AFTER));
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
    Some(icon(glyph, SIDE).color(ink).key(key).label(why.clone()).help(why))
}

/// Why the account is paused, and when Ore tries again on its own.
fn tried_again(why: &ServerError, until: Timestamp) -> String {
    format!("{why} Ore tries again at {}.", format::time_of_day(until))
}
