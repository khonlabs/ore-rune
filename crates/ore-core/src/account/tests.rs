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
    for keeps in [Provider::Demo, Provider::Gmail, Provider::Microsoft] {
        assert!(keeps.keeps_sent(), "{} files it", keeps.name());
    }
}

#[test]
fn listed_aliases_count_each_address_once_and_none_that_names_no_mailbox() {
    let account = account();
    let alias = |email: &str, name: &str| SenderAlias { name: name.into(), ..SenderAlias::new(email) };

    let listed = vec![
        alias(" sales@home.example ", "Sales"),
        alias("ME@home.example", "Me"),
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
    for typed in [Provider::Demo, Provider::Icloud(servers()), Provider::Imap(servers()), Provider::Microsoft] {
        assert!(!typed.lists_senders(), "{} accounts' are written by the person", typed.name());
    }
}
