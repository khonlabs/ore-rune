//! The scenes of adding an account, and of signing one in again: the sheet open on a provider, filled in
//! and signing in. None reaches a server: what one would say is said here.

use std::path::PathBuf;

use ore_core::adding::{Failure, Field, GoogleClient, Kind, NotSignedIn, Offer, Preset, Trial, Via};
use ore_core::{MailStore, Protocol, ServerError, fixture};
use ore_feature_accounts as accounts;
use ore_sync::google::{self, ShutOut};

use super::{App, scene_reading};
use crate::app::signing_in::shut_out_of;

/// The file of a client of the person's own, as Google Cloud gives it.
const CLIENT_FILE: &str = r#"{"installed":{"client_id":"1234567890-ore.apps.googleusercontent.com",
    "project_id":"nok-mail","client_secret":"demo"}}"#;

/// Add Account over the welcome, open on `offer`.
fn adding(s: &mut App, offer: Offer) {
    s.store.replace(MailStore::new());
    accounts::add(s, offer);
}

pub(super) fn choosing(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    accounts::choose(s);
}

pub(super) fn icloud(s: &mut App) {
    adding(s, Offer::Password(Kind::Icloud));
    enter(s, &[(Field::Email, "nok@icloud.com"), (Field::Password, "abcd-efgh-ijkl-mnop")]);
}

pub(super) fn icloud_signing_in(s: &mut App) {
    icloud(s);
    signing_in(s);
}

pub(super) fn icloud_refused(s: &mut App) {
    icloud(s);
    refused(s, "Authentication failed.");
}

pub(super) fn preset(s: &mut App) {
    adding(s, Offer::Password(Kind::Preset(Preset::Yahoo)));
    enter(s, &[(Field::Email, "nok.chaiyo@yahoo.com"), (Field::Password, "abcdefghijklmnop")]);
}

pub(super) fn other(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    accounts::add(s, Offer::Password(Kind::Imap));
    enter(
        s,
        &[
            (Field::Name, "Nok Chaiyo"),
            (Field::Email, "nok@chaiyo.example"),
            (Field::Password, "correct horse battery"),
            (Field::Host(Protocol::Imap), "imap.chaiyo.example"),
            (Field::Host(Protocol::Smtp), "smtp.chaiyo.example"),
        ],
    );
}

pub(super) fn password_again(s: &mut App) {
    scene_reading(s, fixture::PERSONAL_INBOX);
    accounts::renew(s, fixture::PERSONAL);
    enter(s, &[(Field::Password, "abcd-efgh-ijkl-mnop")]);
}

pub(super) fn gmail(s: &mut App) {
    adding(s, Offer::Password(Kind::Gmail));
    enter(s, &[(Field::Email, "nok.chaiyo@gmail.com"), (Field::Password, "abcd efgh ijkl mnop")]);
}

pub(super) fn gmail_refused(s: &mut App) {
    gmail(s);
    refused(s, "[AUTHENTICATIONFAILED] Invalid credentials");
}

pub(super) fn own_client(s: &mut App) {
    adding(s, Offer::Web(Via::OwnGoogle));
}

pub(super) fn own_client_chosen(s: &mut App) {
    own_client(s);
    choose(s, CLIENT_FILE);
}

pub(super) fn own_client_unread(s: &mut App) {
    own_client(s);
    choose(s, r#"{"type":"service_account"}"#);
}

pub(super) fn in_browser(s: &mut App) {
    own_client_chosen(s);
    signing_in(s);
    accounts::page_opened(s, "https://accounts.google.com/o/oauth2/v2/auth".to_owned(), Ok(()));
}

pub(super) fn api_off(s: &mut App) {
    own_client_chosen(s);
    signing_in(s);
    if let Ok(client) = read(CLIENT_FILE) {
        ended(s, shut_out_of("nok@chaiyo.example", ShutOut::SwitchedOff, &client));
    }
}

pub(super) fn founder(s: &mut App) {
    adding(s, Offer::Web(Via::FounderGoogle));
    enter(s, &[(Field::FounderCode, "correct horse battery")]);
}

pub(super) fn outlook(s: &mut App) {
    adding(s, Offer::Web(Via::Microsoft));
}

pub(super) fn page_again(s: &mut App) {
    signing_in_again(s, true);
}

pub(super) fn client_again(s: &mut App) {
    signing_in_again(s, false);
}

/// Reconnect Account for the work account, whether or not the client it signed in through is `kept`.
fn signing_in_again(s: &mut App, kept: bool) {
    scene_reading(s, fixture::WORK_INBOX);
    accounts::renew(s, fixture::WORK);
    accounts::client_kept(s, fixture::WORK, kept);
}

fn read(file: &str) -> Result<GoogleClient, String> {
    google::read_client(file.as_bytes())
}

/// The person chose a file that holds `file`: in the sheet alone, as there is none for a worker to read.
fn choose(s: &mut App, file: &str) {
    let chosen = PathBuf::from("client_secret.json");
    accounts::step(&mut s.account_sheet, accounts::Event::ChoseClient(chosen.clone()));
    accounts::client_read(s, chosen, read(file));
}

/// Enters each text in its field of the account sheet, as the person types it.
fn enter(s: &mut App, entries: &[(Field, &str)]) {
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
fn signing_in(s: &mut App) -> Option<Trial> {
    let read = s.account_sheet.form()?.read(&s.store);
    let trial = match &read {
        Ok(accounts::Attempt::Password { trial, .. }) => Some((**trial).clone()),
        Ok(accounts::Attempt::Web(_)) | Err(_) => None,
    };
    accounts::step(&mut s.account_sheet, accounts::Event::Submitted(read.map(Box::new)));
    trial
}

/// The servers turned the password entered down, saying `why`.
fn refused(s: &mut App, why: &str) {
    if let Some(trial) = signing_in(s) {
        let error = ServerError::SignInRefused(why.to_owned());
        let why = trial.why_not(&NotSignedIn { protocol: Protocol::Imap, error });
        ended(s, why.into());
    }
}

/// The sign-in the sheet waits for ended in `failure`.
fn ended(s: &mut App, failure: Failure) {
    accounts::step(&mut s.account_sheet, accounts::Event::SignedIn(Err(failure)));
}
