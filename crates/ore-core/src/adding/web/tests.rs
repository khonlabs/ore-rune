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
fn a_sign_in_that_renews_takes_no_other_account_than_its_own_and_one_that_adds_takes_any() {
    let account = signed_in(AccountId(9), Provider::Gmail, "nok@gmail.com", None);
    let renew = WebSignIn::Renew(Renewal::of(&account).unwrap(), None);
    assert_eq!(renew.service(), Service::Google);
    assert_eq!(renew.mismatch("nok@gmail.com"), None);
    assert!(renew.mismatch("ploy@gmail.com").is_some());
    let add = WebSignIn::Add(Access::FounderGoogle(Secret::new("open sesame")));
    assert_eq!((add.service(), add.mismatch("ploy@gmail.com")), (Service::Google, None));
}

#[test]
fn gmail_is_offered_first_and_is_where_adding_an_account_starts() {
    assert_eq!(Offer::LEADING.map(Offer::name), ["Gmail", "iCloud Mail", "Outlook"]);
    assert_eq!(Offer::default(), Offer::LEADING[0]);
    assert_eq!(Offer::default(), Offer::Password(Kind::Gmail), "with an app password, unless they say otherwise");
    assert_eq!(Offer::OTHER.name(), "Other Mail Server");
    assert_eq!(Offer::presets().next().map(Offer::name), Some("Yahoo Mail"));
}

#[test]
fn gmail_is_picked_between_two_ways_with_the_founders_to_turn_to_and_everything_else_has_one() {
    let (password, own, founder) =
        (Offer::Password(Kind::Gmail), Offer::Web(Via::OwnGoogle), Offer::Web(Via::FounderGoogle));
    for way in [password, own, founder] {
        assert_eq!((way.ways(), way.name()), (&[password, own][..], "Gmail"));
    }
    assert!(own.turns_to(founder) && founder.turns_to(own) && founder.turns_to(password));
    assert!(!own.turns_to(own) && !own.turns_to(Offer::Web(Via::Microsoft)));
    for one_way in
        [Offer::Password(Kind::Icloud), Offer::Web(Via::Microsoft), Offer::OTHER].into_iter().chain(Offer::presets())
    {
        assert!(one_way.ways().is_empty(), "{}", one_way.name());
    }
    let servers = crate::fixture::servers();
    assert_eq!(Service::of(&Provider::GmailImap(servers)), None, "signs in with a password, not on Google's page");
}

#[test]
fn an_account_signs_in_again_through_another_client_only_where_the_person_can_give_one() {
    for via in Via::to_give(Service::Google) {
        assert_eq!(via.service(), Service::Google);
    }
    assert!(Via::to_give(Service::Microsoft).is_empty(), "Ore's own, for everyone");
    let client = GoogleClient { id: "1-a".to_owned(), secret: Secret::new("shh"), project: None };
    assert_eq!(Access::OwnGoogle(client.clone()).via(), Via::OwnGoogle);
    assert!(!format!("{client:?}").contains("shh"), "its secret never shows");
}

#[test]
fn the_founders_code_is_taken_without_the_space_it_was_copied_with() {
    assert_eq!(founder_code("  Open-Sesame\n"), Ok(Secret::new("Open-Sesame")));
    assert_eq!(founder_code(" ").unwrap_err().field, Field::FounderCode);
}
