use ore_keychain::MemoryKeychain;

use super::*;
use crate::google::testing::{Scripted, answer, registered};

const ACCOUNT: AccountId = AccountId(4);

/// A keychain keeping a sign-in through `id`, which Google handed `refresh`.
fn keeping(id: &str, refresh: &str) -> Arc<MemoryKeychain> {
    let keychain = Arc::new(MemoryKeychain::new());
    keychain.write(ACCOUNT, &keep(&registered(id), &Secret::new(refresh))).unwrap();
    keychain
}

fn grant(id: &str, refresh: &str) -> Grant {
    Grant { client: client(&registered(id)), refresh: Secret::new(refresh) }
}

#[test]
fn a_sign_in_is_kept_with_the_client_it_went_through() {
    let keychain = keeping("1-a", "1//0g");
    let kept = GoogleGrant::new(keychain.clone(), ACCOUNT);
    assert_eq!(kept.read(), Ok(grant("1-a", "1//0g")));
    assert_eq!(kept_client(&*keychain, ACCOUNT), Ok(Some(registered("1-a"))));
    assert_eq!(kept.replace(&grant("1-a", "1//0g"), &Secret::new("1//0h")), Ok(true));
    assert_eq!(kept.read(), Ok(grant("1-a", "1//0h")), "through the same client");
}

#[test]
fn a_sign_in_kept_without_its_client_is_to_be_made_again() {
    let keychain = Arc::new(MemoryKeychain::new());
    let kept = GoogleGrant::new(keychain.clone(), ACCOUNT);
    for nothing_to_trade in [None, Some("1//0g")] {
        if let Some(refresh) = nothing_to_trade {
            keychain.write(ACCOUNT, &Secret::new(refresh)).unwrap();
        }
        assert_eq!(kept.read(), Err(ServerError::NoCredentials));
        assert_eq!(kept_client(&*keychain, ACCOUNT), Ok(None));
        assert_eq!(kept.replace(&grant("1-a", "1//0g"), &Secret::new("1//0h")), Ok(false));
    }
    assert_eq!(keychain.read(ACCOUNT).unwrap(), Some(Secret::new("1//0g")), "left as it was");
}

#[test]
fn a_token_handed_out_late_never_takes_the_place_of_what_the_person_did_since() {
    let keychain = keeping("1-a", "1//0g");
    let kept = GoogleGrant::new(keychain.clone(), ACCOUNT);
    let traded = kept.read().unwrap();
    keychain.write(ACCOUNT, &keep(&registered("2-b"), &Secret::new("1//0g"))).unwrap();
    assert_eq!(kept.replace(&traded, &Secret::new("1//0h")), Ok(false), "signed in again, through another client");
    assert_eq!(kept.read(), Ok(grant("2-b", "1//0g")));
    keychain.delete(ACCOUNT).unwrap();
    assert_eq!(kept.replace(&traded, &Secret::new("1//0h")), Ok(false), "removed");
    assert_eq!(keychain.read(ACCOUNT).unwrap(), None);
}

#[test]
fn access_ends_by_the_token_alone_however_it_was_kept() {
    let google = Scripted::answering(vec![answer(200, ""), answer(200, "")]);
    revoke(&*google, &keep(&registered("1-a"), &Secret::new("1//0g"))).unwrap();
    revoke(&*google, &Secret::new("1//0g")).unwrap();
    for asked in google.asked() {
        assert_eq!((asked.url.as_str(), asked.body.as_slice()), (REVOKE, &b"token=1%2F%2F0g"[..]));
    }
}
