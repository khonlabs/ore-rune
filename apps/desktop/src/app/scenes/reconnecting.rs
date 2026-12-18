//! The scenes of an account whose sign-in its service took back: the ways to reconnect it.

use ore_core::{Account, MailboxRole, Provider, ServerError};
use ore_sync::demo::DemoServer;
use ore_sync::{CalendarSession, Session, Transport, Watch};

use super::super::App;
use super::super::sync::{Revoker, Servers, Syncs, demo};
use super::{Here, scene_demo_account, scene_demo_reading};

/// The demo account signed in on Google's page, whose sign-in Google took back since: the key
/// beside its name, and a message that couldn't download, each with Reconnect….
pub(super) fn reading(s: &mut App) {
    signed_out_by_google(s);
    scene_demo_reading(s, MailboxRole::Archive, "Lease renewal for 2027");
}

/// …its page in Settings, saying why, over the mail.
pub(super) fn settings(s: &mut App) {
    reading(s);
    s.settings.open();
    if let Some(account) = s.store.account(demo::ACCOUNT) {
        s.settings.open_account(account);
    }
}

/// The demo account as a Gmail account signed in on Google's page, its server turning every call
/// down as Google does a sign-in it took back.
fn signed_out_by_google(s: &mut App) {
    let account = Account { provider: Provider::Gmail, ..demo::account() };
    if let Err(err) = s.store.add_account(account, Vec::new()) {
        panic!("the demo account doesn’t fit beside the fixture’s: {err}");
    }
    let revoked = ServerError::SignInRefused("Token has been expired or revoked.".to_owned());
    let server = scene_demo_account(s, Some(revoked), Here::All);
    s.syncs = Syncs::new(Box::new(AsGmail(server)), s.wake.clone());
}

/// The demo account's server, standing in for Gmail: a scene reaches no Google.
struct AsGmail(DemoServer);

impl Servers for AsGmail {
    fn session(&mut self, account: &Account) -> Option<Box<dyn Session>> {
        (account.id == demo::ACCOUNT).then(|| Box::new(self.0.session()) as Box<dyn Session>)
    }

    fn transport(&mut self, _: &Account) -> Option<Box<dyn Transport>> {
        None
    }

    fn watch(&mut self, _: &Account) -> Option<Box<dyn Watch>> {
        None
    }

    fn calendar(&mut self, _: &Account) -> Option<Box<dyn CalendarSession>> {
        None
    }

    fn revoker(&self, _: &Account) -> Option<Revoker> {
        None
    }
}
