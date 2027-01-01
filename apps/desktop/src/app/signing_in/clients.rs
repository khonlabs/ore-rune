//! What the account sheet asks of the Google clients people sign in through, read on a worker: the file
//! of the person's own, and whether the client an account signed in through before is kept with it.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use ore_core::AccountId;
use ore_core::adding::GoogleClient;
use ore_keychain::Keychain;
use ore_sync::google;

/// The client `file` is of, or what to tell the person who chose it.
pub(super) fn read(file: &Path) -> Result<GoogleClient, String> {
    let bytes = bytes(file).map_err(|err| format!("Ore couldn’t read the file: {err}."))?;
    google::read_client(&bytes)
}

/// What `file` holds, as far as a client's file is long: of any other, the start alone is enough to tell.
fn bytes(file: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(file)?.take(google::LONGEST_FILE).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Whether `keychain` keeps the client `account` signed in through before. While the credential store
/// can't say, it may: signing in again through it then says what is wrong there.
pub(super) fn keeps(keychain: &dyn Keychain, account: AccountId) -> bool {
    google::kept_client(keychain, account).map_or(true, |client| client.is_some())
}
