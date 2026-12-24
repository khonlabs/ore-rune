//! The scenes of adding an account: the sheet open on a provider, filled in and signing in.

use ore_core::adding::{Field, Kind, Offer, Trial};
use ore_feature_accounts as accounts;

use super::App;

/// Add Account open on iCloud Mail, an address and its app-specific password entered.
pub(super) fn icloud(s: &mut App) {
    accounts::add(s, Offer::Password(Kind::Icloud));
    enter(s, &[(Field::Email, "nok@icloud.com"), (Field::Password, "abcd-efgh-ijkl-mnop")]);
}

/// Add Account open on Gmail with an app password, an address and the password entered.
pub(super) fn gmail_password(s: &mut App) {
    accounts::add(s, Offer::Password(Kind::Gmail));
    enter(s, &[(Field::Email, "nok.chaiyo@gmail.com"), (Field::Password, "abcd efgh ijkl mnop")]);
}

/// Enters each text in its field of the account sheet, as the person types it.
pub(super) fn enter(s: &mut App, entries: &[(Field, &str)]) {
    for &(field, text) in entries {
        if let Some(edit) = s.account_sheet.field_mut(field) {
            edit.replace_text(text);
        }
        accounts::step(&mut s.account_sheet, accounts::Event::Edited);
    }
}

/// Has the account sheet sign in with what was entered: the servers it tries, when it signs in to
/// them with a password. The sheet waits for a sign-in the scene never starts, as a snapshot
/// reaches no server.
pub(super) fn signing_in(s: &mut App) -> Option<Trial> {
    let read = s.account_sheet.form()?.read(&s.store);
    let trial = match &read {
        Ok(accounts::Attempt::Password { trial, .. }) => Some((**trial).clone()),
        Ok(accounts::Attempt::Web(_)) | Err(_) => None,
    };
    accounts::step(&mut s.account_sheet, accounts::Event::Submitted(read.map(Box::new)));
    trial
}
