use super::*;

/// Where `preset` keeps and sends the mail of `email`.
fn hosts(preset: Preset, email: &str) -> [String; 2] {
    let Servers { imap, smtp } = preset.servers(email);
    [imap.host, smtp.host]
}

#[test]
fn every_providers_servers_are_private_and_signed_in_to_as_the_whole_address() {
    for preset in Preset::ALL {
        let Servers { imap, smtp } = preset.servers(preset.example());
        assert_eq!((imap.port, imap.security), (993, Security::Tls), "{}", preset.name());
        let smtp_port = if preset == Preset::Naver { 587 } else { 465 };
        assert_eq!(smtp.port, smtp_port, "{}", preset.name());
        assert_eq!(smtp.port, smtp.security.usual_port(Protocol::Smtp), "{}", preset.name());
        assert_eq!([imap.username, smtp.username], [preset.example(); 2]);
    }
}

#[test]
fn an_address_kept_apart_by_its_domain_finds_its_own_servers() {
    assert_eq!(hosts(Preset::Zoho, "ploy@ZohoMail.com"), ["imap.zoho.com", "smtp.zoho.com"]);
    assert_eq!(hosts(Preset::Zoho, "ploy@ploy.example"), ["imappro.zoho.com", "smtppro.zoho.com"]);
    assert_eq!(hosts(Preset::Gmx, "ploy@gmx.de"), ["imap.gmx.net", "mail.gmx.net"]);
    assert_eq!(hosts(Preset::Gmx, "ploy@gmx.us"), ["imap.gmx.com", "mail.gmx.com"]);
    assert_eq!(hosts(Preset::NetEase, "ploy@126.com"), ["imap.126.com", "smtp.126.com"]);
    assert_eq!(hosts(Preset::Yahoo, ""), ["imap.mail.yahoo.com", "smtp.mail.yahoo.com"], "before any is typed");
}

#[test]
fn an_account_is_known_again_by_the_servers_it_is_on() {
    for preset in Preset::ALL {
        assert_eq!(Preset::of(&preset.servers(preset.example())), Some(preset), "{}", preset.name());
        assert_eq!(Preset::of(&preset.servers("ploy@ploy.example")), Some(preset), "{}", preset.name());
    }
    assert_eq!(Preset::of(&Preset::Gmx.servers("ploy@gmx.de")), Some(Preset::Gmx));
    assert_eq!(Preset::of(&Servers::gmail("ploy@gmail.com")), None);
}

#[test]
fn yandex_is_tried_by_the_whole_address_then_by_the_name_before_the_at() {
    assert_eq!(Preset::Yandex.usernames("ploy@yandex.com"), ["ploy@yandex.com", "ploy"]);
    assert_eq!(Preset::Yahoo.usernames("ploy@yahoo.com"), ["ploy@yahoo.com"]);
}
