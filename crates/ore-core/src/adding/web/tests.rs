use super::*;
use crate::{Directory, fixture};

#[test]
fn a_google_account_files_with_labels_and_is_named_as_google_says() {
    let account = signed_in(AccountId(9), Provider::Gmail, "nok@gmail.com", Some("Nok\nChaiyo"));
    assert_eq!(account.provider, Provider::Gmail);
    assert_eq!(account.organization, Organization::Labels);
    assert_eq!((account.email.as_str(), account.display_name.as_str()), ("nok@gmail.com", "Nok Chaiyo"));
    let unnamed = signed_in(AccountId(9), Provider::Gmail, "nok@gmail.com", Some("  "));
    assert_eq!(unnamed.display_name, "nok");
    assert_eq!(Service::of(&account.provider), Some(Service::Google));
    assert_eq!(Service::of(&Provider::Demo), None);
}

#[test]
fn a_microsoft_account_files_in_folders_and_signs_in_again_on_microsofts_page() {
    let outlook = Provider::Microsoft(Directory::Personal);
    let account = signed_in(AccountId(9), outlook.clone(), "nok@outlook.com", Some("Nok Chaiyo"));
    assert_eq!((account.provider.clone(), account.organization), (outlook, Organization::Folders));
    assert_eq!(account.display_name, "Nok Chaiyo");
    assert_eq!(Service::of(&account.provider), Some(Service::Microsoft));
    let renewal = Renewal::of(&account).unwrap();
    assert_eq!(
        renewal.mismatch("ploy@outlook.com").as_deref(),
        Some("You signed in to Microsoft as ploy@outlook.com. Sign in as nok@outlook.com to keep its mail in step.")
    );
}

#[test]
fn an_account_ore_has_already_isnt_added_twice() {
    let store = fixture::demo();
    let email = &store.accounts()[0].email.to_uppercase();
    assert_eq!(already_in(&store, email), Some(format!("{email} is in Ore already.")));
    assert_eq!(already_in(&store, "someone.new@gmail.com"), None);
}

#[test]
fn only_the_accounts_own_sign_in_renews_it() {
    let account = signed_in(AccountId(9), Provider::Gmail, "nok@gmail.com", None);
    let renewal = Renewal::of(&account).unwrap();
    assert_eq!(renewal, Renewal { service: Service::Google, account: AccountId(9), email: "nok@gmail.com".to_owned() });
    assert_eq!(renewal.mismatch("Nok@Gmail.com"), None);
    assert_eq!(
        renewal.mismatch("ploy@gmail.com").as_deref(),
        Some("You signed in to Google as ploy@gmail.com. Sign in as nok@gmail.com to keep its mail in step.")
    );
    let icloud = Account::new(AccountId(1), Provider::Demo, "a@icloud.com", "A");
    assert_eq!(Renewal::of(&icloud), None);
}

#[test]
fn a_sign_in_that_renews_offers_the_accounts_address_and_takes_no_other() {
    let account = signed_in(AccountId(9), Provider::Gmail, "nok@gmail.com", None);
    let renew = WebSignIn::Renew(Renewal::of(&account).unwrap());
    assert_eq!((renew.service(), renew.hint()), (Service::Google, Some("nok@gmail.com")));
    assert_eq!(renew.mismatch("nok@gmail.com"), None);
    assert!(renew.mismatch("ploy@gmail.com").is_some());
    let add = WebSignIn::Add(Service::Google);
    assert_eq!((add.service(), add.hint(), add.mismatch("ploy@gmail.com")), (Service::Google, None, None));
}

#[test]
fn gmail_is_offered_first_and_is_where_adding_an_account_starts() {
    assert_eq!(Offer::ALL.map(Offer::name), ["Gmail", "iCloud Mail", "Outlook", "Other Mail Server"]);
    assert_eq!(Offer::default(), Offer::Web(Service::Google));
    assert_eq!(Offer::default().instead(), Some(Offer::Password(Kind::Gmail)), "or with an app password");
    assert_eq!(Kind::ALL.map(Kind::name), ["Gmail", "iCloud Mail", "Other Mail Server"]);
}

#[test]
fn gmail_is_added_on_googles_page_or_with_an_app_password_and_nothing_else_two_ways() {
    let (page, password) = (Offer::Web(Service::Google), Offer::Password(Kind::Gmail));
    assert_eq!((page.instead(), password.instead()), (Some(password), Some(page)));
    assert_eq!(page.name(), password.name());
    for one_way in [Offer::Password(Kind::Icloud), Offer::Web(Service::Microsoft), Offer::Password(Kind::Imap)] {
        assert_eq!(one_way.instead(), None, "{}", one_way.name());
    }
    let servers = crate::fixture::servers();
    assert_eq!(Service::of(&Provider::GmailImap(servers)), None, "signs in with a password, not on Google's page");
}
