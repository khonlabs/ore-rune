use ore_keychain::MemoryKeychain;

use super::*;

const ACCOUNT: AccountId = AccountId(4);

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
    let token = RefreshToken::new(keychain.clone(), ACCOUNT);
    assert_eq!(token.read(), Err(ServerError::NoCredentials));
    keychain.write(ACCOUNT, &Secret::new("refresh-1")).unwrap();
    assert_eq!(token.read(), Ok(Secret::new("refresh-1")));
    token.replace(&Secret::new("refresh-2")).unwrap();
    assert_eq!(token.read(), Ok(Secret::new("refresh-2")));
    assert_eq!(keychain.read(ACCOUNT).unwrap(), Some(Secret::new("refresh-2")));
}

#[test]
fn a_refresh_token_handed_out_once_its_account_is_removed_is_never_kept() {
    let keychain = Arc::new(MemoryKeychain::new());
    let token = RefreshToken::new(keychain.clone(), ACCOUNT);
    keychain.write(ACCOUNT, &Secret::new("refresh-1")).unwrap();
    assert_eq!(token.read(), Ok(Secret::new("refresh-1")), "traded");
    keychain.delete(ACCOUNT).unwrap();
    assert_eq!(token.replace(&Secret::new("refresh-2")), Err(ServerError::NoCredentials));
    assert_eq!(keychain.read(ACCOUNT).unwrap(), None, "gone with its account");
}
