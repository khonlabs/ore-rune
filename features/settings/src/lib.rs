//! Settings: a panel over the window, opened with the gear at the foot of the sidebar or with ⌘,
//! ([`OPEN`]), or by the window at one of its settings, marked there ([`open_at`]). Its pages are
//! General, where the person makes those of the [`Choices`] that hold for the whole app (how Ore looks,
//! whether the window works in tabs, what Ore tells of beyond it) and, where the host's system tells,
//! sees which app opens email links ([`MailApp`]) and whether the system shows Ore's notifications
//! ([`NotificationAccess`]), and, where the copy keeps itself current, which Ore it is and its
//! updates ([`Updates`]), which also put a button at the foot of the sidebar while a newer Ore
//! waits for the person ([`update_button`]); Accounts, which adds an account, puts the accounts in
//! the sidebar's order and opens each to sign it in again, name it, say how its mail goes out
//! and remove it; Mail, with the rest of the [`Choices`], of how mail is listed, read and sent;
//! Calendar, where the host's calendar lays out its own choices
//! ([`SettingsHost::calendar_settings`]); AI, which sets the assistant up with a provider, the
//! person's own key for it and its model ([`AiPage`]); and Shortcuts, which turns single keys off or on,
//! lists every key, as the host's features read them ([`SettingsHost::shortcuts`]), and changes each
//! to the keys the person presses for it. The host keeps
//! each choice and each change to an account, and carries it out where it applies.

#![forbid(unsafe_code)]

mod account;
mod accounts;
mod ai;
mod choices;
mod filters;
mod general;
mod mail;
mod mail_app;
mod notifications;
mod panel;
mod shortcuts;
mod updates;

use ore_ai::{AskId, Provider};
use ore_core::document::Href;
use ore_core::sync::Status;
use ore_core::{AccountEdit, AccountId, MailStore, Secret};
use ore_ui::keys::{Binding, Change, Keyboard, Keys, ShortcutGroup};
use ore_ui::{Scheme, icons, widgets};
use rune::{Chord, ChordKey, ChordMod, El, Tx};
use rune_kit::Kit;

pub use ai::AiPage;
pub use ai::key::{key_kept, key_missing};
pub use ai::model::{models_listed, wants_models};
pub use ai::style::{Unlearned, forget_style, learn_style, style_learned};
pub use choices::{Appearance, Choice, Choices, UNDO_SEND_CHOICES, undo_send_title};
pub use mail_app::{Asking, Effect as MailAppEffect, Event as MailAppEvent, Handler, MailApp};
pub use notifications::NotificationAccess;
pub use panel::{Page, Settings, Spot, close, open_at, overlay};
pub use updates::{Last, Offer as UpdatesOffer, Phase as UpdatesPhase, Updates};

/// ⌘, on a Mac, Ctrl+, elsewhere: opens Settings, as in every Mac app.
pub const OPEN: Binding<()> =
    Binding::new("window.settings", (), Keys::chords(&[Chord::new(ChordKey::Char(',')).with(ChordMod::Primary)]));

/// What Settings needs from the app that embeds it.
pub trait SettingsHost: 'static {
    fn settings(&self) -> &Settings;
    fn settings_mut(&mut self) -> &mut Settings;
    /// What the person chose for the whole app.
    fn choices(&self) -> &Choices;
    /// Whether the system has a web view to show mail in; where it has none, General leaves out the choice
    /// of what shows it.
    fn has_web_view(&self) -> bool;
    /// Takes in `choice`, carries it out and keeps it for the next launch.
    fn make_choice(&mut self, choice: Choice);
    /// Every key that works, grouped as the Shortcuts page lists them, from the tables the keys
    /// are read by.
    fn shortcuts(&self) -> Vec<ShortcutGroup>;
    /// The keyboard as the person set it up, with the keys they changed.
    fn keyboard(&self) -> Keyboard<'_>;
    /// Takes in `changes` to the shortcuts, together, and keeps them for the next launch.
    fn change_shortcuts(&mut self, changes: Vec<Change>);
    /// Gives every shortcut back the keys it comes with, those [`Self::shortcuts`] doesn't list now too,
    /// and keeps that for the next launch.
    fn restore_shortcuts(&mut self);
    /// The mail, whose accounts the Accounts page lists and edits.
    fn store(&self) -> &MailStore;
    /// Takes `edit` for account `id`, and keeps it.
    fn edit_account(&mut self, id: AccountId, edit: AccountEdit);
    /// Lets mail from `email` into account `id` again, and says so.
    fn unblock(&mut self, id: AccountId, email: &str);
    /// Runs `filter` on the mail account `id` already holds, as the person asked as they kept it,
    /// and tells them what it found.
    fn filter_existing(&mut self, id: AccountId, filter: &ore_core::Filter);
    /// Puts account `id` at `position` among the accounts, from the top of the sidebar.
    fn move_account(&mut self, id: AccountId, position: usize);
    /// Removes account `id`, and all Ore holds of it on this computer; ends Ore's access to it at
    /// its provider too, where `removal` says. `tx` is the window's, for what closes with the
    /// account.
    fn remove_account(&mut self, id: AccountId, removal: Removal, tx: &mut Tx);
    /// Opens `href` with the system: a page of the person's account, in their browser. `tx` is the
    /// window's, to open it with.
    fn open_link(&mut self, href: &Href, tx: &mut Tx);
    /// Opens the way to add an account, over Settings.
    fn add_account(&mut self);
    /// Where keeping account `id` in step with its server stands; None when it is kept here alone.
    fn sync_status(&self, id: AccountId) -> Option<Status>;
    /// Opens the way to sign account `id` in again, over Settings: with a new password, or on its
    /// service's page.
    fn reconnect(&mut self, id: AccountId);
    /// Which app opens email links, where the system says and lets Ore become it; `None` where
    /// it doesn't, and General leaves the row out.
    fn mail_app(&self) -> Option<&MailApp>;
    /// Asks the system to make Ore the app that opens email links ([`MailAppEvent::Ask`]).
    fn make_default_mail_app(&mut self);
    /// Whether the system shows Ore's notifications, as last heard; `None` until it says.
    fn notification_access(&self) -> Option<NotificationAccess>;
    /// Opens the system's settings at Ore's notifications, where the person turns them back on.
    /// `tx` is the window's, to open them with.
    fn open_notification_settings(&mut self, tx: &mut Tx);
    /// Which Ore this is and its updates, where the copy keeps itself current; `None` where it
    /// doesn't (one built from source, say), and General leaves the row out.
    fn updates(&self) -> Option<&Updates>;
    /// Looks for a newer Ore now.
    fn check_for_updates(&mut self);
    /// Takes the newer Ore on offer ([`UpdatesOffer::Restart`], [`UpdatesOffer::Download`]): puts
    /// the one downloaded in place and opens it in place of this one, or opens its download where
    /// this copy can't replace itself.
    fn install_update(&mut self);
    /// The Calendar page, as the calendar lays out its own choices; what it lays over the page,
    /// as an open menu, goes in `layer`.
    fn calendar_settings(&self, k: &Kit, layer: &mut Vec<El>) -> El;
    /// Closes what the Calendar page has open over it, as the person leaves it.
    fn close_calendar_settings(&mut self);
    /// What the person set up for the assistant.
    fn ai_setup(&self) -> &ore_ai::Setup;
    /// Takes in `change` to the assistant's setup, and keeps it for the next launch. True when it
    /// changed anything.
    fn change_ai(&mut self, change: ore_ai::Change) -> bool;
    /// Keeps `key` as `provider`'s in the credential store, off the UI thread. Once kept, it takes in
    /// what that changes ([`ore_ai::Setup::keeping_key`], as it was asked) and tells the page with
    /// [`key_kept`].
    fn keep_key(&mut self, provider: Provider, key: Secret);
    /// Forgets `provider`'s key, as [`SettingsHost::keep_key`] keeps one.
    fn forget_key(&mut self, provider: Provider);
    /// Learns how the person writes from account `id`: reads the newest mail they sent from it,
    /// off the UI thread, then has the provider describe it, as the request it gives back; the
    /// page is told what came of it with [`style_learned`].
    fn learn_style(&mut self, id: AccountId) -> AskId;
    /// Stops request `ask`, a style being learned: mail not read yet stays unread, and nothing
    /// more is sent.
    fn stop_learning(&mut self, ask: AskId);
}

/// How far removing an account reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removal {
    /// What Ore holds of it on this computer goes; Ore's access to the account stays.
    Here,
    /// Ore's access to the account ends too, at its provider and so on every computer: only for an
    /// account whose provider ends it when Ore asks ([`ore_core::Revocation::OnRequest`]).
    Revoking,
}

/// Asks whether to remove the account open in Settings, as its Remove… button does.
pub fn ask_to_remove_account<H: SettingsHost>(host: &mut H) {
    account::ask_removal(host);
}

/// The button at the foot of the sidebar while a newer Ore waits for the person: Restart to Update
/// once it is downloaded, Download Update where this copy can't put it in its own place. None
/// otherwise, and where the copy doesn't keep itself current.
pub fn update_button<H: SettingsHost>(host: &H, scheme: &Scheme) -> Option<El> {
    updates::button::<H>(host.updates()?, &scheme.kit)
}

/// The gear at the foot of the sidebar, which opens Settings.
pub fn button<H: SettingsHost>(host: &H, scheme: &Scheme) -> El {
    let mut button =
        widgets::quiet_button(&icons::SETTINGS, "Settings").on_press(|host: &mut H| host.settings_mut().open());
    if let Some(hint) = host.keyboard().hint(&OPEN) {
        button = button.shortcut(hint);
    }
    button.build(&scheme.kit).key("settings-button")
}

#[cfg(test)]
mod tests;
