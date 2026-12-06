//! Adding accounts and renewing their passwords. The Add Account sheet asks for an iCloud Mail
//! address and an app-specific password, or for any other provider's IMAP and SMTP servers; the
//! Password Required sheet asks an account whose servers turned its password down for a new one.
//! Either signs in with what was entered before anything is kept, and says what went wrong when
//! that fails. Before Ore has any account, the window welcomes the person with the way to add one.
//!
//! What the sheet shows is one state machine, [`Sheet`]; signing in goes through
//! [`AccountsHost`], whose answer comes back through [`signed_in`].

#![forbid(unsafe_code)]

mod sheet;
mod state;
mod welcome;

use ore_core::adding::Kind;
use ore_core::{AccountId, MailStore};
use ore_ui::{Scheme, icons};
use rune::El;
use rune_kit::{IconButton, IconButtonVariant};

pub use state::{Attempt, Effect, Event, Form, Phase, Purpose, Said, Sheet, State, step};
pub use welcome::view as welcome;

/// What adding accounts needs from the app that embeds it.
pub trait AccountsHost: 'static {
    /// The mail, whose accounts a new one mustn't repeat.
    fn store(&self) -> &MailStore;
    fn sheet(&self) -> &Sheet;
    fn sheet_mut(&mut self) -> &mut Sheet;
    /// Signs in as `attempt` says, away from the window, and keeps its password once its servers
    /// took it: the account it adds goes in then, or the account it renews syncs again. The end
    /// comes back through [`signed_in`].
    fn sign_in(&mut self, attempt: Attempt);
    /// Stops waiting for the sign-in under way: the person cancelled it. What it comes to
    /// changes nothing, and a password it kept for an account never added is forgotten.
    fn stop_signing_in(&mut self);
}

/// Opens Add Account on the form for `kind`, unless the sheet is open already.
pub fn add<H: AccountsHost>(host: &mut H, kind: Kind) {
    act(host, Event::Add(kind));
}

/// Opens Password Required for `account`, unless the sheet is open already or the account signs
/// in with no password Ore keeps.
pub fn renew<H: AccountsHost>(host: &mut H, account: AccountId) {
    let Some(account) = host.store().account(account).cloned() else { return };
    act(host, Event::Renew(&account));
}

/// The sign-in [`AccountsHost::sign_in`] ran has ended: its servers took it, or what to tell the
/// person.
pub fn signed_in<H: AccountsHost>(host: &mut H, signed_in: Result<(), String>) {
    act(host, Event::SignedIn(signed_in));
}

/// Tells the sheet the accounts changed: asking for the password of an account removed meanwhile,
/// it closes.
pub fn refresh<H: AccountsHost>(host: &mut H) {
    let gone = host.sheet().renewing().is_some_and(|account| host.store().account(account).is_none());
    if gone {
        act(host, Event::Cancel);
    }
}

/// The button at the foot of the sidebar that opens Add Account, on the form for the kind most
/// people add.
pub fn button<H: AccountsHost>(scheme: &Scheme) -> El {
    IconButton::new(&icons::ADD_ACCOUNT)
        .variant(IconButtonVariant::GhostMuted)
        .label("Add Account")
        .help("Add Account")
        .on_press(|host: &mut H| add(host, Kind::default()))
        .build(&scheme.kit)
        .key("add-account-button")
}

/// The sheet, laid in `layer` while it is open.
pub fn overlay<H: AccountsHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    if let Some(form) = host.sheet().form() {
        sheet::view::<H>(form, &scheme.kit, layer);
    }
}

/// Tries what the form holds: Sign In, Save, or Return in one of its fields.
pub(crate) fn submit<H: AccountsHost>(host: &mut H) {
    let Some(form) = host.sheet().form().filter(|form| form.can_submit()) else { return };
    let read = form.read(host.store()).map(Box::new);
    act(host, Event::Submitted(read));
}

/// Moves the sheet on by `event`, and does what that asks.
pub(crate) fn act<H: AccountsHost>(host: &mut H, event: Event<'_>) {
    match step(host.sheet_mut(), event) {
        Effect::None => {}
        Effect::SignIn(attempt) => host.sign_in(*attempt),
        Effect::StopSigningIn => host.stop_signing_in(),
    }
}

#[cfg(test)]
mod tests;
