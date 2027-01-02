//! Adding accounts and signing them in again. Add Account starts from whose mail it is: Gmail, iCloud
//! Mail or Outlook, one of the other providers whose servers Ore knows, or any other server. Its form
//! then asks for an address and a password, most often one the provider makes for an app, and for the
//! servers Ore doesn't know; or it sends the person to their service's page to sign in there: Microsoft's
//! for Outlook, Google's for a Gmail account without an app password, through a client of their own,
//! whose file they choose, or the founder's, which their invite code opens. Reconnect Account asks an
//! account whose servers turned its password down for a new one, or sends the person back to their
//! service's page. Each signs in before anything is kept, and says what went wrong when that fails.
//! Before Ore has any account, the window welcomes the person with the way to add one, Gmail first.
//!
//! What the sheet shows is one state machine, [`Sheet`]; what takes a while goes through
//! [`AccountsHost`]: signing in, whose answer comes back through [`page_opened`] and [`signed_in`],
//! and reading what signs in, through [`client_read`] and [`client_kept`].

#![forbid(unsafe_code)]

mod picker;
mod provider;
mod sheet;
mod state;
mod welcome;

use std::path::PathBuf;

use ore_core::adding::{Failure, GoogleClient, Offer, Service, Via};
use ore_core::{AccountId, MailStore};
use ore_ui::{Scheme, icons, widgets};
use rune::El;

pub use state::{Again, Attempt, Browser, ClientFile, Effect, Event, Form, Phase, Purpose, Said, Sheet, step};
pub use welcome::view as welcome;

/// What adding accounts needs from the app that embeds it.
pub trait AccountsHost: 'static {
    /// The mail, whose accounts a new one mustn't repeat.
    fn store(&self) -> &MailStore;
    fn sheet(&self) -> &Sheet;
    fn sheet_mut(&mut self) -> &mut Sheet;
    /// Whether people can sign in `via` a service's page: this copy of Ore knows how.
    fn signs_in_via(&self, via: Via) -> bool;
    /// Signs in as `attempt` says, away from the window, and keeps what signs the account in once
    /// that was taken: the account it adds goes in then, or the account it renews syncs again. A
    /// sign-in on a service's page has the person's browser open the page, and says so through
    /// [`page_opened`]; the end comes back through [`signed_in`].
    fn sign_in(&mut self, attempt: Attempt);
    /// Looks, away from the window, whether the client `account` signed in through before was kept with
    /// it: the answer comes back through [`client_kept`].
    fn find_client(&mut self, account: AccountId);
    /// Reads, away from the window, the `file` Google gave for a client of the person's own: what it
    /// says comes back through [`client_read`].
    fn read_client(&mut self, file: PathBuf);
    /// Stops waiting for the sign-in under way: the person cancelled it. What it comes to
    /// changes nothing, and what it kept for an account never added is forgotten.
    fn stop_signing_in(&mut self);
}

/// The mail most people have, Gmail first, as far as this copy of Ore can add it.
fn offers<H: AccountsHost>(host: &H) -> Vec<Offer> {
    Offer::LEADING.into_iter().filter(|&offer| can_add(host, offer)).collect()
}

/// The ways to add the mail of `offer` the person picks between, as far as this copy of Ore can.
fn ways<H: AccountsHost>(host: &H, offer: Offer) -> Vec<Offer> {
    offer.ways().iter().copied().filter(|&way| can_add(host, way)).collect()
}

/// Whether accounts can be added as `offer` says: with a password always, on a service's page
/// where this copy of Ore knows how to sign in on it.
fn can_add<H: AccountsHost>(host: &H, offer: Offer) -> bool {
    match offer {
        Offer::Password(_) => true,
        Offer::Web(via) => host.signs_in_via(via),
    }
}

/// The clients the person may turn to on `form` in place of the one it signs in `via` on the page of
/// `service`, each with what turns to it, as far as this copy of Ore knows how. The one an account
/// signed in through before is none of those they give.
fn other_clients<H: AccountsHost>(
    host: &H,
    form: &Form,
    service: Service,
    via: Option<Via>,
) -> Vec<(Option<Via>, Event<'static>)> {
    let others: Vec<(Option<Via>, Event<'static>)> = match form.purpose() {
        Purpose::Add(_) => {
            Via::to_give(service).iter().map(|&other| (Some(other), Event::Turn(Offer::Web(other)))).collect()
        }
        Purpose::SignInAgain { through, .. } => {
            through.choices(service).into_iter().map(|other| (other, Event::PickAgain(other))).collect()
        }
        Purpose::Renew { .. } => Vec::new(),
    };
    let offered = |other: Option<Via>| other != via && other.is_none_or(|other| host.signs_in_via(other));
    others.into_iter().filter(|(other, _)| offered(*other)).collect()
}

/// Opens Add Account on the providers to choose among, unless the sheet is open already.
pub fn choose<H: AccountsHost>(host: &mut H) {
    if !host.sheet().is_open() {
        act(host, Event::Choose);
    }
}

/// Opens Add Account on the form for `offer`, unless a form is open already or this copy of Ore
/// can't add it.
pub fn add<H: AccountsHost>(host: &mut H, offer: Offer) {
    if can_add(host, offer) {
        act(host, Event::Add(offer));
    }
}

/// Opens Reconnect Account for `account`, unless the sheet is open already or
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
pub fn signed_in<H: AccountsHost>(host: &mut H, signed_in: Result<(), Failure>) {
    act(host, Event::SignedIn(signed_in));
}

/// Whether the client `account` signed in through before was `kept` with it, as
/// [`AccountsHost::find_client`] was asked.
pub fn client_kept<H: AccountsHost>(host: &mut H, account: AccountId, kept: bool) {
    act(host, Event::ClientKept { account, kept });
}

/// What the `file` [`AccountsHost::read_client`] was asked for reads as, or what to tell the person.
pub fn client_read<H: AccountsHost>(host: &mut H, file: PathBuf, read: Result<GoogleClient, String>) {
    act(host, Event::ClientRead { file, read });
}

/// Tells the sheet the accounts changed: signing in again an account removed meanwhile, it
/// closes.
pub fn refresh<H: AccountsHost>(host: &mut H) {
    let gone = host.sheet().renewing().is_some_and(|account| host.store().account(account).is_none());
    if gone {
        act(host, Event::Cancel);
    }
}

/// The button at the foot of the sidebar that opens Add Account.
pub fn button<H: AccountsHost>(scheme: &Scheme) -> El {
    widgets::quiet_button(&icons::ADD_ACCOUNT, "Add Account")
        .on_press(|host: &mut H| choose(host))
        .build(&scheme.kit)
        .key("add-account-button")
}

/// The sheet, laid in `layer` while it is open.
pub fn overlay<H: AccountsHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    sheet::view(host, &scheme.kit, layer);
}

/// Tries what the form holds: Sign In, Reconnect, or Return in one of its fields.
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
        Effect::FindClient(account) => host.find_client(account),
        Effect::ReadClient(file) => host.read_client(file),
        Effect::StopSigningIn => host.stop_signing_in(),
    }
}

#[cfg(test)]
mod tests;
