use super::*;
use crate::fixture::{self, PERSONAL, WORK};

fn icloud(email: &str, password: &str) -> Entered {
    Entered { email: email.to_owned(), password: Secret::new(password), ..Entered::new(Kind::Icloud) }
}

fn gmail(email: &str, password: &str) -> Entered {
    Entered { email: email.to_owned(), password: Secret::new(password), ..Entered::new(Kind::Gmail) }
}

/// An account on `imap_host` and `smtp_host`, as `email`, with the rest as entered fresh.
fn other(email: &str, imap_host: &str, smtp_host: &str) -> Entered {
    let mut entered = Entered::new(Kind::Imap);
    entered.email = email.to_owned();
    entered.password = Secret::new("a password");
    entered.imap.host = imap_host.to_owned();
    entered.smtp.host = smtp_host.to_owned();
    entered
}

fn tried(tries: &Tries) -> Vec<Server> {
    tries.each().collect()
}

fn problem(entered: &Entered) -> Problem {
    read(entered, &MailStore::new()).expect_err("refused")
}

#[test]
fn icloud_mail_is_tried_by_the_name_before_the_at_on_imap_and_the_whole_address_on_smtp() {
    let entered = Entered { name: "  Ploy Siri ".to_owned(), ..icloud(" ploy@icloud.com ", "abcd-efgh-ijkl-mnop") };
    let trial = read(&entered, &MailStore::new()).unwrap();

    assert_eq!((trial.kind, trial.email.as_str(), trial.name.as_str()), (Kind::Icloud, "ploy@icloud.com", "Ploy Siri"));
    let icloud = |local: &str, email: &str| Servers::icloud(local, email);
    let as_local = icloud("ploy", "ploy@icloud.com");
    let as_address = icloud("ploy@icloud.com", "ploy");
    assert_eq!(tried(&trial.imap), [as_local.imap, as_address.imap]);
    assert_eq!(tried(&trial.smtp), [as_local.smtp, as_address.smtp]);
}

#[test]
fn icloud_mail_signs_in_only_with_an_icloud_address() {
    for email in ["ploy@icloud.com", "ploy@ME.com", "ploy@mac.com"] {
        assert!(read(&icloud(email, "abcd"), &MailStore::new()).is_ok(), "{email}");
    }
    for email in ["ploy@gmail.com", "ploy@ploy.example", "ploy@icloud.com.example"] {
        let refused = problem(&icloud(email, "abcd"));
        assert_eq!(refused.field, Field::Email, "{email}");
        assert!(refused.why.contains("name@icloud.com"), "{email}: {}", refused.why);
    }
}

#[test]
fn gmail_is_signed_in_to_as_the_whole_address_whatever_its_domain() {
    for email in ["ploy@gmail.com", "ploy@googlemail.com", "ploy@ploy.example"] {
        let trial = read(&gmail(email, "abcd efgh ijkl mnop"), &MailStore::new()).unwrap();
        let servers = Servers::gmail(email);
        assert_eq!((tried(&trial.imap), tried(&trial.smtp)), (vec![servers.imap], vec![servers.smtp]), "{email}");
    }
    let servers = Servers::gmail("ploy@gmail.com");
    let ends = |server: &Server| (server.host.clone(), server.port, server.security);
    assert_eq!(ends(&servers.imap), ("imap.gmail.com".to_owned(), 993, Security::Tls));
    assert_eq!(ends(&servers.smtp), ("smtp.gmail.com".to_owned(), 465, Security::Tls));
}

#[test]
fn a_gmail_account_added_with_an_app_password_files_with_labels_and_renews_it() {
    let trial = read(&gmail("ploy@gmail.com", "abcd"), &MailStore::new()).unwrap();
    let servers = Servers::gmail("ploy@gmail.com");
    let account = trial.account(AccountId(7), servers.clone());
    assert_eq!(account.provider, Provider::GmailImap(servers.clone()));
    assert_eq!(account.organization, Organization::Labels);

    let renewing = Trial::renewing(&account).unwrap();
    assert_eq!((renewing.kind, tried(&renewing.imap)), (Kind::Gmail, vec![servers.imap]));
    let refused = NotSignedIn { protocol: Protocol::Imap, error: ServerError::SignInRefused(String::new()) };
    let why = renewing.why_not(&refused);
    assert!(why.contains("app password") && why.contains("IMAP off"), "{why}");
}

#[test]
fn a_known_providers_account_is_an_imap_one_whose_password_it_makes() {
    let entered = |preset: Preset, email: &str| Entered {
        email: email.to_owned(),
        password: Secret::new("abcd efgh"),
        ..Entered::new(Kind::Preset(preset))
    };
    let trial = read(&entered(Preset::Yahoo, "ploy@yahoo.com"), &MailStore::new()).unwrap();
    let servers = Preset::Yahoo.servers("ploy@yahoo.com");
    assert_eq!((tried(&trial.imap), tried(&trial.smtp)), (vec![servers.imap.clone()], vec![servers.smtp.clone()]));
    assert_eq!(trial.kind.password("abcd efgh").expose(), "abcdefgh", "an app password");
    assert_eq!(Kind::Preset(Preset::Gmx).password("abcd efgh").expose(), "abcd efgh", "the account's own");

    let account = trial.account(AccountId(7), servers.clone());
    assert_eq!((&account.provider, account.organization), (&Provider::Imap(servers), Organization::Folders));
    let renewing = Trial::renewing(&account).unwrap();
    assert_eq!(renewing.kind, Kind::Preset(Preset::Yahoo), "known again by its servers");

    let error = || ServerError::SignInRefused("The server said: NO".to_owned());
    let why = renewing.why_not(&NotSignedIn { protocol: Protocol::Imap, error: error() });
    assert_eq!(
        why,
        "Yahoo Mail turned down the address or password. It takes an app password, not the account’s own password. \
         IMAP may also be off in Yahoo Mail’s settings. The server said: NO"
    );
    let gmx = read(&entered(Preset::Gmx, "ploy@gmx.com"), &MailStore::new()).unwrap();
    let why = gmx.why_not(&NotSignedIn { protocol: Protocol::Smtp, error: error() });
    assert!(why.starts_with("GMX turned down the address or password. IMAP may"), "{why}");

    let yandex = read(&entered(Preset::Yandex, "ploy@yandex.com"), &MailStore::new()).unwrap();
    let usernames: Vec<String> = yandex.smtp.each().map(|server| server.username).collect();
    assert_eq!(usernames, ["ploy@yandex.com", "ploy"]);
}

#[test]
fn an_app_specific_password_loses_the_spaces_it_was_pasted_with_and_any_other_is_kept_whole() {
    assert_eq!(Kind::Icloud.password(" abcd efgh\nijkl-mnop ").expose(), "abcdefghijkl-mnop");
    assert_eq!(Kind::Gmail.password("abcd efgh ijkl mnop").expose(), "abcdefghijklmnop");
    assert_eq!(
        problem(&gmail("ploy@gmail.com", "  ")),
        Problem::new(Field::Password, "Enter an app password for Ore.")
    );
    assert_eq!(Kind::Imap.password(" correct horse ").expose(), " correct horse ");

    let refused = problem(&icloud("ploy@icloud.com", " \n "));
    assert_eq!(refused, Problem::new(Field::Password, "Enter an app-specific password for Ore."));
    let blank =
        Entered { password: Secret::default(), ..other("ploy@ploy.example", "imap.ploy.example", "smtp.ploy.example") };
    assert_eq!(problem(&blank).field, Field::Password);
}

#[test]
fn an_address_without_its_domain_or_with_room_for_a_command_is_refused() {
    for email in ["", "ploy", "ploy@", "@icloud.com", "ploy@localhost", "ploy @icloud.com", "ploy@icloud.com>"] {
        let refused = problem(&icloud(email, "abcd"));
        assert_eq!(refused.field, Field::Email, "{email:?}");
        assert!(refused.why.starts_with("Enter a full email address"), "{email:?}");
    }
}

#[test]
fn an_address_already_in_ore_is_refused_whatever_kind_it_was_added_as() {
    let store = fixture::demo();
    let personal = store.account(PERSONAL).unwrap().email.clone();
    let work = store.account(WORK).unwrap().email.to_uppercase();
    for email in [personal, work] {
        let entered = other(&email, "imap.example.com", "smtp.example.com");
        let refused = read(&entered, &store).expect_err("in Ore already");
        assert_eq!(refused, Problem::new(Field::Email, format!("{email} is in Ore already.")));
    }
}

#[test]
fn another_servers_ports_follow_their_security_unless_the_person_names_one() {
    let mut entered = other("ploy@ploy.example", " imap.ploy.example ", "smtp.ploy.example");
    let trial = read(&entered, &MailStore::new()).unwrap();
    assert_eq!(trial.kind, Kind::Imap);
    assert_eq!(tried(&trial.imap), [Server::new("imap.ploy.example", 993, Security::Tls, "ploy@ploy.example")]);
    assert_eq!(tried(&trial.smtp), [Server::new("smtp.ploy.example", 587, Security::StartTls, "ploy@ploy.example")]);

    entered.imap.security = Security::StartTls;
    entered.smtp.security = Security::Tls;
    entered.imap.username = " ploy ".to_owned();
    entered.smtp.port = " 2525 ".to_owned();
    let trial = read(&entered, &MailStore::new()).unwrap();
    assert_eq!(tried(&trial.imap), [Server::new("imap.ploy.example", 143, Security::StartTls, "ploy")]);
    assert_eq!(tried(&trial.smtp), [Server::new("smtp.ploy.example", 2525, Security::Tls, "ploy@ploy.example")]);
}

#[test]
fn another_server_needs_its_name_alone_and_a_port_that_is_one() {
    let entered = |imap: &str, port: &str| Entered {
        imap: EnteredServer { host: imap.to_owned(), port: port.to_owned(), ..EnteredServer::new(Security::Tls) },
        ..other("ploy@ploy.example", "", "smtp.ploy.example")
    };
    let cases = [
        ("", "", Field::Host(Protocol::Imap), "Enter the IMAP server, such as imap.example.com."),
        (
            "imaps://imap.ploy.example",
            "",
            Field::Host(Protocol::Imap),
            "Enter only the server’s name, such as imap.example.com.",
        ),
        (
            "imap ploy.example",
            "",
            Field::Host(Protocol::Imap),
            "Enter only the server’s name, such as imap.example.com.",
        ),
        ("imap.ploy.example:993", "", Field::Host(Protocol::Imap), "Enter the port in its own field."),
        (
            "ploy example.bücher",
            "",
            Field::Host(Protocol::Imap),
            "Enter only the server’s name, such as imap.example.com.",
        ),
        ("imap.ploy.example", "0", Field::Port(Protocol::Imap), "The IMAP port is a number from 1 to 65535."),
        ("imap.ploy.example", "99999", Field::Port(Protocol::Imap), "The IMAP port is a number from 1 to 65535."),
        ("imap.ploy.example", "nine", Field::Port(Protocol::Imap), "The IMAP port is a number from 1 to 65535."),
    ];
    for (host, port, field, why) in cases {
        assert_eq!(problem(&entered(host, port)), Problem::new(field, why), "{host:?} {port:?}");
    }
    let unnamed_smtp = other("ploy@ploy.example", "imap.ploy.example", " ");
    assert_eq!(
        problem(&unnamed_smtp),
        Problem::new(Field::Host(Protocol::Smtp), "Enter the SMTP server, such as smtp.example.com.")
    );
    for (typed, host) in [
        ("[2001:db8::1]", "2001:db8::1"),
        ("2001:DB8::1", "2001:db8::1"),
        ("192.0.2.7", "192.0.2.7"),
        ("mail_1.ploy.example", "mail_1.ploy.example"),
        ("imap.bücher.example", "imap.xn--bcher-kva.example"),
    ] {
        let read = read(&entered(typed, ""), &MailStore::new()).unwrap();
        assert_eq!(read.imap.each().next().unwrap().host, host, "as it is looked up, and as a certificate names it");
    }
}

#[test]
fn an_account_unnamed_sends_under_the_name_before_the_at_and_a_name_keeps_to_one_line() {
    let unnamed = read(&icloud("ploy.siri@icloud.com", "abcd"), &MailStore::new()).unwrap();
    assert_eq!(unnamed.name, "ploy.siri");
    let broken = Entered { name: "Ploy\r\nBcc: someone".to_owned(), ..icloud("ploy@icloud.com", "abcd") };
    assert_eq!(read(&broken, &MailStore::new()).unwrap().name, "Ploy  Bcc: someone");
}

#[test]
fn the_account_added_keeps_the_usernames_its_servers_took() {
    let trial = read(&icloud("ploy@icloud.com", "abcd"), &MailStore::new()).unwrap();
    let took = Servers::icloud("ploy@icloud.com", "ploy@icloud.com");
    let account = trial.account(AccountId(7), took.clone());
    assert_eq!(account, Account::new(AccountId(7), Provider::Icloud(took), "ploy@icloud.com", "ploy"));

    let trial = read(&other("ploy@ploy.example", "imap.ploy.example", "smtp.ploy.example"), &MailStore::new()).unwrap();
    let servers = Servers { imap: tried(&trial.imap).remove(0), smtp: tried(&trial.smtp).remove(0) };
    assert_eq!(trial.account(AccountId(8), servers.clone()).provider, Provider::Imap(servers));
}

#[test]
fn renewing_a_password_tries_the_servers_an_account_signs_in_to_as_they_took_it() {
    let store = fixture::demo();
    let personal = store.account(PERSONAL).unwrap();
    let Provider::Icloud(servers) = &personal.provider else { panic!("an iCloud account") };
    let trial = Trial::renewing(personal).unwrap();
    assert_eq!((trial.kind, trial.email.as_str()), (Kind::Icloud, personal.email.as_str()));
    assert_eq!(tried(&trial.imap), std::slice::from_ref(&servers.imap));
    assert_eq!(tried(&trial.smtp), std::slice::from_ref(&servers.smtp));
    assert_eq!(trial.account(PERSONAL, servers.clone()).provider, personal.provider);

    assert_eq!(Trial::renewing(store.account(WORK).unwrap()), None, "Gmail signs in another way");
}

#[test]
fn an_account_reconnects_with_its_password_or_on_its_services_page_and_one_with_neither_doesnt() {
    let store = fixture::demo();
    let personal = store.account(PERSONAL).unwrap();
    let work = store.account(WORK).unwrap();
    let password = Trial::renewing(personal).map(Box::new).map(Reconnection::Password);
    assert_eq!(Reconnection::of(personal), password);
    assert_eq!(Reconnection::of(work), Renewal::of(work).map(Reconnection::Web));
    assert!(matches!(Reconnection::of(work), Some(Reconnection::Web(_))), "Gmail signs in on Google's page");

    let demo = Account::new(AccountId(9), Provider::Demo, "a@example.com", "A");
    assert_eq!(Reconnection::of(&demo), None, "nothing Ore keeps signs it in");
}

#[test]
fn each_server_listens_where_its_security_usually_has_it() {
    let ports = [Security::Tls, Security::StartTls]
        .map(|security| (security.usual_port(Protocol::Imap), security.usual_port(Protocol::Smtp)));
    assert_eq!(ports, [(993, 465), (143, 587)]);
}

#[test]
fn a_sign_in_that_didnt_work_says_which_server_and_why() {
    let icloud = read(&icloud("ploy@icloud.com", "abcd"), &MailStore::new()).unwrap();
    let refused = |protocol| NotSignedIn {
        protocol,
        error: ServerError::SignInRefused("The server said: [AUTHENTICATIONFAILED] Invalid credentials".to_owned()),
    };
    assert!(icloud.why_not(&refused(Protocol::Smtp)).contains("app-specific password"));

    let other = read(&other("ploy@ploy.example", "imap.ploy.example", "smtp.ploy.example"), &MailStore::new()).unwrap();
    assert_eq!(
        other.why_not(&refused(Protocol::Smtp)),
        "smtp.ploy.example turned down the SMTP username or password. The server said: [AUTHENTICATIONFAILED] \
         Invalid credentials"
    );
    let unreachable = NotSignedIn {
        protocol: Protocol::Imap,
        error: ServerError::Unavailable("The server couldn’t be reached: Connection refused.".to_owned()),
    };
    assert_eq!(
        other.why_not(&unreachable),
        "Ore couldn’t sign in to imap.ploy.example. The server couldn’t be reached: Connection refused."
    );
}
