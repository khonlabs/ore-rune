use super::*;

fn account() -> Account {
    let mut account = Account::new(AccountId(1), Provider::Imap(crate::fixture::servers()), "me@home.example", "Me");
    account.aliases = vec![SenderAlias {
        email: "support@home.example".into(),
        name: "Support".into(),
        reply_to: "help@home.example".into(),
        is_own: false,
    }];
    account
}

#[test]
fn an_edit_changes_its_one_field_and_says_whether_it_did() {
    let mut account = account();

    assert!(account.edit(AccountEdit::Nickname("Home".into())));
    assert!(account.edit(AccountEdit::DisplayName("Ploy".into())));
    assert!(account.edit(AccountEdit::Signature("— Ploy".into())));
    assert!(account.edit(AccountEdit::Aliases(Vec::new())));

    assert_eq!((account.title(), account.display_name.as_str()), ("Home", "Ploy"));
    assert_eq!((account.signature.as_str(), account.aliases.len()), ("— Ploy", 0));
    assert!(!account.edit(AccountEdit::Nickname("Home".into())));
    assert!(!account.edit(AccountEdit::Aliases(Vec::new())));
}

#[test]
fn typed_aliases_keep_what_was_stored_with_an_address_already_there() {
    let account = account();
    assert_eq!(account.aliases_text(), "support@home.example");

    let aliases =
        account.read_aliases("SUPPORT@home.example; sales@home.example\nme@home.example, sales@home.example").unwrap();

    assert_eq!(aliases, [account.aliases[0].clone(), SenderAlias::new("sales@home.example")]);
    assert_eq!(account.read_aliases("  ,  ").unwrap(), []);
}

#[test]
fn typed_aliases_that_name_no_mailbox_are_given_back_as_written() {
    let account = account();

    let invalid = account.read_aliases("ok@home.example, nobody, a@b@c.example, x@localhost, y@.example, z@d.example.");

    assert_eq!(invalid.unwrap_err(), ["nobody", "a@b@c.example", "x@localhost", "y@.example", "z@d.example."]);
    assert_eq!(account.read_aliases("<x@home.example>").unwrap_err(), ["<x@home.example>"]);
}

#[test]
fn ore_files_what_it_sends_in_sent_only_where_the_sending_server_doesnt() {
    let servers = crate::fixture::servers;
    assert!(!Provider::Imap(servers()).keeps_sent(), "an SMTP server keeps no copy");
    assert!(!Provider::Icloud(servers()).keeps_sent());
    let gmail = Provider::GmailImap(servers());
    for keeps in [Provider::Demo, Provider::Gmail, gmail, Provider::Microsoft(Directory::Personal)] {
        assert!(keeps.keeps_sent(), "{} files it", keeps.name());
    }
}

#[test]
fn listed_aliases_count_each_address_once_and_none_that_names_no_mailbox() {
    let account = account();
    let alias = |email: &str, name: &str| SenderAlias { name: name.into(), ..SenderAlias::new(email) };

    let listed = vec![
        alias("ME@home.example", ""),
        alias(" sales@home.example ", "Sales"),
        alias("SALES@home.example", "Sales again"),
        alias("nobody", ""),
        alias("team@work.example", ""),
    ];

    let aliases = account.listed_aliases(listed);
    assert_eq!(aliases, [alias("sales@home.example", "Sales"), alias("team@work.example", "")]);
}

#[test]
fn only_gmail_lists_the_addresses_an_account_sends_from() {
    let servers = crate::fixture::servers;
    assert!(Provider::Gmail.lists_senders());
    let outlook = Provider::Microsoft(Directory::Organization);
    let gmail_imap = Provider::GmailImap(servers());
    for typed in [Provider::Demo, Provider::Icloud(servers()), Provider::Imap(servers()), gmail_imap, outlook] {
        assert!(!typed.lists_senders(), "{} accounts' are written by the person", typed.name());
    }
}

#[test]
fn google_ends_its_grant_when_asked_and_microsoft_leaves_it_to_the_person_on_their_accounts_page() {
    let servers = crate::fixture::servers;
    for kept in [Provider::Demo, Provider::Icloud(servers()), Provider::Imap(servers()), Provider::GmailImap(servers())]
    {
        assert_eq!(kept.revocation(), Revocation::None, "{}", kept.name());
    }
    assert_eq!(Provider::Gmail.revocation(), Revocation::OnRequest);
    assert_eq!(
        Provider::Microsoft(Directory::Personal).revocation(),
        Revocation::ByPerson("https://account.live.com/consent/Manage")
    );
    assert_eq!(
        Provider::Microsoft(Directory::Organization).revocation(),
        Revocation::ByPerson("https://myapps.microsoft.com"),
        "work and school accounts' My Apps"
    );
}

#[test]
fn a_microsoft_sign_in_is_personal_only_in_the_tenant_personal_accounts_share() {
    assert_eq!(Directory::of_tenant(Some("9188040d-6c67-4c5b-b112-36a304b66dad")), Directory::Personal);
    assert_eq!(Directory::of_tenant(Some("9188040D-6C67-4C5B-B112-36A304B66DAD")), Directory::Personal);
    assert_eq!(Directory::of_tenant(Some("72f988bf-86f1-41af-91ab-2d7cd011db47")), Directory::Organization);
    assert_eq!(Directory::of_tenant(None), Directory::Organization);
}

#[test]
fn an_address_mail_comes_to_all_the_same_is_the_persons_too() {
    let servers = crate::fixture::servers;
    let account = |provider: Provider, email: &str| Account::new(AccountId(1), provider, email, "Me");

    let gmail = account(Provider::Gmail, "ploy.srisuk@gmail.com");
    for theirs in ["ploy.srisuk+shop@gmail.com", "PloySrisuk@gmail.com", "p.loysrisuk+a+b@googlemail.com"] {
        assert!(gmail.owns(theirs), "{theirs}");
        assert!(!gmail.can_send_from(theirs), "though nothing goes from {theirs}");
    }
    assert!(!gmail.owns("ploy@gmail.com"));

    let workspace = account(Provider::GmailImap(servers()), "ploy.s@ore.example");
    assert!(workspace.owns("ploy.s+lists@ore.example"));
    assert!(!workspace.owns("ploys@ore.example"), "dots count but at gmail.com");
    assert!(account(Provider::Icloud(servers()), "ploy@icloud.com").owns("ploy+x@icloud.com"));
    assert!(account(Provider::Microsoft(Directory::Personal), "ploy@outlook.com").owns("ploy+x@outlook.com"));
    assert!(!account(Provider::Imap(servers()), "ploy@home.example").owns("ploy+x@home.example"));
}

#[test]
fn an_icloud_address_is_one_mailbox_at_each_of_apples_domains() {
    let icloud = Account::new(AccountId(1), Provider::Icloud(crate::fixture::servers()), "ploy@icloud.com", "Me");
    for theirs in ["ploy@me.com", "Ploy@MAC.com", "ploy+shop@me.com"] {
        assert!(icloud.owns(theirs), "{theirs}");
    }
    assert!(!icloud.owns("ploy@example.com"));

    let elsewhere = Account::new(AccountId(1), Provider::Imap(crate::fixture::servers()), "ploy@icloud.com", "Me");
    assert!(!elsewhere.owns("ploy@me.com"), "another server's rules are its own");
    let outlook = Account::new(AccountId(1), Provider::Microsoft(Directory::Personal), "ploy@outlook.com", "Me");
    assert!(!outlook.owns("ploy@hotmail.com"), "someone else may have the name there");
}

#[test]
fn mail_is_answered_from_the_address_it_came_to_however_it_was_written() {
    let mut account = Account::new(AccountId(1), Provider::Gmail, "me@gmail.com", "Me");
    account.aliases = vec![SenderAlias::new("support@work.example"), SenderAlias::new("me+shop@gmail.com")];
    let answers = |to: &[&str]| {
        let recipients: Vec<Address> = to.iter().map(|email| Address::email(*email)).collect();
        account.reply_sender(&recipients).email
    };

    assert_eq!(answers(&["anan@example.com", "Support+x@Work.example"]), "support@work.example");
    assert_eq!(answers(&["m.e@googlemail.com", "support@work.example"]), "me@gmail.com", "the first that is theirs");
    assert_eq!(answers(&["me+shop@gmail.com"]), "me+shop@gmail.com", "the very address, when mail goes from it");
    assert_eq!(answers(&["anan@example.com"]), "me@gmail.com");
}

#[test]
fn new_mail_goes_from_the_address_the_server_sends_from_by_default() {
    let mut account = Account::new(AccountId(1), Provider::Gmail, "me@gmail.com", "Me");
    let work = SenderAlias { name: "Me at Work".into(), ..SenderAlias::new("me@work.example") };
    let own = SenderAlias { reply_to: "replies@work.example".into(), ..SenderAlias::new("Me@gmail.com") };
    let emails = |account: &Account| account.senders().into_iter().map(|sender| sender.email).collect::<Vec<_>>();
    account.aliases = vec![work.clone()];
    assert_eq!(account.default_sender().email, "me@gmail.com", "its own, unless the server says otherwise");
    assert_eq!(emails(&account), ["me@gmail.com", "me@work.example"]);

    account.aliases = account.listed_aliases(vec![work.clone(), own.clone()]);
    assert_eq!(account.default_sender(), Address::new("Me at Work", "me@work.example"));
    assert_eq!(emails(&account), ["me@work.example", "Me@gmail.com"], "each once");
    assert_eq!(account.sender("me@gmail.com"), Address::new("Me", "Me@gmail.com"), "under the account's name");
    assert_eq!(account.reply_to("me@gmail.com"), Some(Address::email("replies@work.example")));
    assert_eq!(account.reply_sender(&[Address::email("me@gmail.com")]).email, "Me@gmail.com");
    assert_eq!(account.reply_sender(&[]).email, "me@work.example", "mail that came to none of them");
    assert_eq!(account.aliases_text(), "me@work.example", "its own is no other address");

    account.aliases = account.listed_aliases(vec![own, work.clone()]);
    assert_eq!(account.default_sender().email, "Me@gmail.com");
    assert!(account.reply_to("me@gmail.com").is_some());
    assert_eq!(account.listed_aliases(vec![SenderAlias::new("me@gmail.com"), work.clone()]), [work], "nothing to say");
}
