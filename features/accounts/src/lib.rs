//! Adding accounts and signing them in again. The Add Account sheet asks for an iCloud Mail
//! address and an app-specific password, or for any other provider's IMAP and SMTP servers, or
//! sends the person to Google's page to sign in to Gmail there; or, where Ore can't sign in there
//! or the person would rather not, asks for a Gmail address and an app password. The Password Required sheet asks an
//! account whose servers turned its password down for a new one; Sign In Required sends the person
//! back to their service's page. Each signs in before anything is kept, and says what went wrong
//! when that fails. Before Ore has any account, the window welcomes the person with the way to add
//! one, Gmail first.
//!
//! What the sheet shows is one state machine, [`Sheet`]; signing in goes through
//! [`AccountsHost`], whose answer comes back through [`page_opened`] and [`signed_in`].

#![forbid(unsafe_code)]

mod sheet;
mod state;
mod welcome;

use ore_core::adding::{Offer, Service};
use ore_core::{AccountId, MailStore};
use ore_ui::{Scheme, icons};
use rune::El;
use rune_kit::{IconButton, IconButtonVariant};

pub use state::{Attempt, Browser, Effect, Event, Form, Phase, Purpose, Said, Sheet, State, step};
pub use welcome::view as welcome;

/// What adding accounts needs from the app that embeds it.
pub trait AccountsHost: 'static {
    /// The mail, whose accounts a new one mustn't repeat.
    fn store(&self) -> &MailStore;
    fn sheet(&self) -> &Sheet;
    fn sheet_mut(&mut self) -> &mut Sheet;
    /// Whether people can sign in on `service`'s page: this copy of Ore knows how.
    fn signs_in_on(&self, service: Service) -> bool;
    /// Signs in as `attempt` says, away from the window, and keeps what signs the account in once
    /// that was taken: the account it adds goes in then, or the account it renews syncs again. A
    /// sign-in on a service's page has the person's browser open the page, and says so through
    /// [`page_opened`]; the end comes back through [`signed_in`].
    fn sign_in(&mut self, attempt: Attempt);
    /// Stops waiting for the sign-in under way: the person cancelled it. What it comes to
    /// changes nothing, and what it kept for an account never added is forgotten.
    fn stop_signing_in(&mut self);
}

/// What Add Account offers, Gmail first: every kind of account that signs in with a password, and
/// each service whose page people can sign in on; where they can't, the other way to add its mail,
/// if it has one.
pub fn offers<H: AccountsHost>(host: &H) -> Vec<Offer> {
    Offer::ALL.into_iter().filter_map(|offer| addable(host, offer)).collect()
}

/// `offer` as this copy of Ore can add it: itself, or else the other way to add the same mail;
/// none where it can do neither.
fn addable<H: AccountsHost>(host: &H, offer: Offer) -> Option<Offer> {
    std::iter::once(offer).chain(offer.instead()).find(|&each| can_add(host, each))
}

/// Whether accounts can be added as `offer` says: with a password always, on a service's page
/// where this copy of Ore knows how to sign in on it.
fn can_add<H: AccountsHost>(host: &H, offer: Offer) -> bool {
    match offer {
        Offer::Password(_) => true,
        Offer::Web(service) => host.signs_in_on(service),
    }
}

/// Opens Add Account on the form for `offer`, unless the sheet is open already: Gmail on Google's
/// page, say, or with an app password where Ore can't sign in there ([`offers`]).
pub fn add<H: AccountsHost>(host: &mut H, offer: Offer) {
    if let Some(offer) = addable(host, offer) {
        act(host, Event::Add(offer));
    }
}

/// Opens Password Required or Sign In Required for `account`, unless the sheet is open already or
/// the account signs in with nothing Ore keeps.
pub fn renew<H: AccountsHost>(host: &mut H, account: AccountId) {
    let Some(account) = host.store().account(account).cloned() else { return };
    act(host, Event::Renew(&account));
}

/// The browser was asked to open `page`, the service's page the sign-in under way waits on: it
/// did, or why it didn't.
pub fn page_opened<H: AccountsHost>(host: &mut H, page: String, opened: Result<(), String>) {
    act(host, Event::PageOpened { page, opened });
}

/// The sign-in [`AccountsHost::sign_in`] ran has ended: it was taken, or what to tell the person.
pub fn signed_in<H: AccountsHost>(host: &mut H, signed_in: Result<(), String>) {
    act(host, Event::SignedIn(signed_in));
}

/// Tells the sheet the accounts changed: signing in again an account removed meanwhile, it
/// closes.
pub fn refresh<H: AccountsHost>(host: &mut H) {
    let gone = host.sheet().renewing().is_some_and(|account| host.store().account(account).is_none());
    if gone {
        act(host, Event::Cancel);
    }
}

/// The button at the foot of the sidebar that opens Add Account, on the form for the account most
/// people add: Gmail.
pub fn button<H: AccountsHost>(scheme: &Scheme) -> El {
    IconButton::new(&icons::ADD_ACCOUNT)
        .variant(IconButtonVariant::GhostMuted)
        .label("Add Account")
        .help("Add Account")
        .on_press(|host: &mut H| add(host, Offer::default()))
        .build(&scheme.kit)
        .key("add-account-button")
}

/// The sheet, laid in `layer` while it is open.
pub fn overlay<H: AccountsHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    if let Some(form) = host.sheet().form() {
        let instead = form.offer().and_then(Offer::instead).filter(|&other| can_add(host, other));
        sheet::view::<H>(form, &offers(host), instead, &scheme.kit, layer);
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
