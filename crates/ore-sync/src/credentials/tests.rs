use ore_keychain::MemoryKeychain;

use super::*;

const ACCOUNT: AccountId = AccountId(4);

/// Ore, as a service that knows it as one client for everyone does.
fn client() -> Client {
    crate::graph::client("ore".to_owned())
}

/// What an account that keeps `refresh` stays signed in by.
fn grant(refresh: &str) -> Grant {
    Grant { client: client(), refresh: Secret::new(refresh) }
}

#[test]
fn a_password_is_read_from_the_store_each_time_or_as_given() {
    let keychain = Arc::new(MemoryKeychain::new());
    let credentials = Credentials::new(keychain.clone(), ACCOUNT);
    assert_eq!(credentials.password(), Err(ServerError::NoCredentials));
    keychain.write(ACCOUNT, &Secret::new("first")).unwrap();
    assert_eq!(credentials.password(), Ok(Secret::new("first")));
    keychain.write(ACCOUNT, &Secret::new("changed")).unwrap();
    assert_eq!(credentials.password(), Ok(Secret::new("changed")));
    assert_eq!(Credentials::given(Secret::new("typed")).password(), Ok(Secret::new("typed")));
}

#[test]
fn a_refresh_token_is_read_and_replaced_in_the_store() {
    let keychain = Arc::new(MemoryKeychain::new());
    let token = RefreshToken::new(client(), keychain.clone(), ACCOUNT);
    assert_eq!(token.read(), Err(ServerError::NoCredentials));
    keychain.write(ACCOUNT, &Secret::new("refresh-1")).unwrap();
    assert_eq!(token.read(), Ok(grant("refresh-1")));
    assert_eq!(token.replace(&grant("refresh-1"), &Secret::new("refresh-2")), Ok(true));
    assert_eq!(token.read(), Ok(grant("refresh-2")));
    assert_eq!(keychain.read(ACCOUNT).unwrap(), Some(Secret::new("refresh-2")));
}

#[test]
fn a_refresh_token_handed_out_once_its_account_is_removed_is_never_kept() {
    let keychain = Arc::new(MemoryKeychain::new());
    let token = RefreshToken::new(client(), keychain.clone(), ACCOUNT);
    keychain.write(ACCOUNT, &Secret::new("refresh-1")).unwrap();
    assert_eq!(token.read(), Ok(grant("refresh-1")), "traded");
    keychain.delete(ACCOUNT).unwrap();
    assert_eq!(token.replace(&grant("refresh-1"), &Secret::new("refresh-2")), Ok(false));
    assert_eq!(keychain.read(ACCOUNT).unwrap(), None, "gone with its account");
}

#[test]
fn a_refresh_token_handed_out_once_the_person_signed_in_again_never_takes_the_new_ones_place() {
    let keychain = Arc::new(MemoryKeychain::new());
    let token = RefreshToken::new(client(), keychain.clone(), ACCOUNT);
    keychain.write(ACCOUNT, &Secret::new("refresh-1")).unwrap();
    assert_eq!(token.read(), Ok(grant("refresh-1")), "traded");
    keychain.write(ACCOUNT, &Secret::new("signed-in-again")).unwrap();
    assert_eq!(token.replace(&grant("refresh-1"), &Secret::new("refresh-2")), Ok(false));
    assert_eq!(token.read(), Ok(grant("signed-in-again")));
}
