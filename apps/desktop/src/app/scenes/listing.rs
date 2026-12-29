//! The scenes of the message list as the person chose to see it, and going on past the mail here.

use ore_core::MailboxRole;
use ore_core::density::Density;
use ore_feature_settings::Choice;

use super::super::App;
use super::{Here, scene_demo_account, scene_demo_mailbox, scene_open_first};

/// The list compact, a line to a message: more of it at a glance, none open.
pub(super) fn compact(s: &mut App) {
    s.make_choice(Choice::ListDensity(Density::Compact));
}

/// …beside the first message open.
pub(super) fn compact_reading(s: &mut App) {
    compact(s);
    scene_open_first(s);
}

/// The demo account's Sent, its older mail not here yet.
pub(super) fn older_mail_coming(s: &mut App) {
    scene_demo_account(s, None, Here::Newest);
    scene_demo_mailbox(s, MailboxRole::Sent);
}

/// …compact.
pub(super) fn older_mail_coming_compact(s: &mut App) {
    compact(s);
    older_mail_coming(s);
}
