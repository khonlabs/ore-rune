use super::*;

fn href(raw: &str) -> Href {
    Href::parse(raw).unwrap_or_else(|| panic!("{raw} is a link"))
}

fn risks(link: &str) -> Vec<LinkRisk> {
    href(link).risks([])
}

#[test]
fn keeps_web_mail_and_phone_links_only() {
    for link in [
        "https://example.com",
        "http://example.com/a?b#c",
        "mailto:a@x.com",
        "MAILTO:a@x.com",
        "HTTPS://X.COM",
        "tel:+6621234567",
        "TEL:+1-800-555-0199",
    ] {
        assert!(Href::parse(link).is_some(), "{link}");
    }
    for link in [
        "",
        "javascript:alert(1)",
        " JavaScript:alert(1)",
        "java\tscript:alert(1)",
        "file:///etc/passwd",
        "data:text/html,<script>",
        "vbscript:x",
        "tel:",
        "tel:12",
        "tel:*2767*3855#",
        "tel:+66;",
        "sms:+6621234567",
        "ore-internal://x",
        "/relative/path",
        "#top",
        "example.com",
        "https:///path",
        "https://",
        "https:example.com",
    ] {
        assert_eq!(Href::parse(link), None, "{link}");
    }
}

#[test]
fn reads_an_href_as_a_browser_does() {
    // Surrounding whitespace and controls go, as do tabs and line breaks inside; spaces are escaped.
    assert_eq!(href(" \u{1}https://x.example/a b\n\tc \r\n").as_str(), "https://x.example/a%20bc");
    // The scheme is lowercased, the rest kept as written.
    assert_eq!(href("HTTPS://X.Example/Path").as_str(), "https://X.Example/Path");
    // A control character left inside, or a line separator, makes no link.
    assert_eq!(Href::parse("https://x.example/a\u{0}b"), None);
    assert_eq!(Href::parse("https://x.example/a\u{2028}b"), None);
    assert_eq!(Href::parse(&format!("https://x.example/{}", "a".repeat(9000))), None);
}

#[test]
fn a_picture_is_loaded_over_https() {
    assert_eq!(
        Href::image("http://x.example/a.png").map(|h| h.as_str().to_owned()),
        Some("https://x.example/a.png".into())
    );
    assert_eq!(
        Href::image("HTTP://x.example/a.png").map(|h| h.as_str().to_owned()),
        Some("https://x.example/a.png".into())
    );
    assert_eq!(
        Href::image("https://x.example/a.png").map(|h| h.as_str().to_owned()),
        Some("https://x.example/a.png".into())
    );
    assert_eq!(Href::image("mailto:a@x.com"), None);
    assert_eq!(Href::image("cid:logo@x"), None);
}

#[test]
fn knows_where_a_link_goes() {
    assert_eq!(href("https://User@Example.COM.:8080/x").host().as_deref(), Some("example.com"));
    assert_eq!(href("http://[2001:db8::1]:80/").host().as_deref(), Some("2001:db8::1"));
    assert_eq!(href("https:\\\\evil.example\\x").host().as_deref(), Some("evil.example"));
    assert_eq!(href("mailto:a@x.com").host(), None);
    assert_eq!(href("mailto:a@x.com").destination(), Destination::Mail);
    assert_eq!(href("https://x.com").destination(), Destination::Web);
    assert_eq!(href("tel:+6621234567").host(), None);
    assert_eq!(href("tel:+6621234567").destination(), Destination::Phone);
}

#[test]
fn a_phone_link_drops_the_spaces_that_group_its_digits() {
    assert_eq!(href(" tel:+1 (800) 555-0199 ").as_str(), "tel:+1(800)555-0199");
    assert_eq!(href("tel:+16699006833,,84512345678#").as_str(), "tel:+16699006833,,84512345678#");
    assert_eq!(href("tel:+1-800-555-0199;ext=12").as_str(), "tel:+1-800-555-0199;ext=12");
}

#[test]
fn a_number_written_out_calls_its_digits() {
    assert_eq!(Href::phone("+44 (0)20 7946 0958").map(|link| link.to_string()).as_deref(), Some("tel:+442079460958"));
    assert_eq!(Href::phone("02-123-4567").map(|link| link.to_string()).as_deref(), Some("tel:021234567"));
    assert_eq!(Href::phone("12"), None);
}

#[test]
fn phone_links_are_never_a_risk() {
    assert!(href("tel:+6621234567").risks(["paypal.com", "+66 2 123 4567"]).is_empty());
}

#[test]
fn finds_the_host_as_the_address_writes_it() {
    let host_of = |raw: &str| {
        let link = href(raw);
        link.host_range().map(|range| link.as_str()[range].to_owned())
    };
    assert_eq!(host_of("https://prize-claims.example/win?id=1").as_deref(), Some("prize-claims.example"));
    assert_eq!(host_of("https://bank.example:pw@203.0.113.7:8443/").as_deref(), Some("203.0.113.7"));
    assert_eq!(host_of("http://[2001:db8::1]:80/").as_deref(), Some("[2001:db8::1]"));
    assert_eq!(host_of("https://Example.COM.").as_deref(), Some("Example.COM."));
    assert_eq!(host_of("https:\\\\evil.example\\x").as_deref(), Some("evil.example"));
    assert_eq!(host_of("mailto:a@x.com"), None);
}

#[test]
fn classifies_misleading_destinations() {
    let cases: [(&str, Vec<LinkRisk>); 12] = [
        (
            "https://www.paypal.com@203.0.113.7/login",
            vec![LinkRisk::Credentials("www.paypal.com".into()), LinkRisk::IpAddress],
        ),
        ("https://user:pass@example.com/", vec![LinkRisk::Credentials("user".into())]),
        ("https://@example.com/", vec![LinkRisk::Credentials(String::new())]),
        ("https://xn--pypal-4ve.com/account", vec![LinkRisk::InternationalizedHost]),
        ("https://login.xn--80ak6aa92e.com/", vec![LinkRisk::InternationalizedHost]),
        // A Cyrillic а in place of the Latin a.
        ("https://p\u{430}ypal.com/", vec![LinkRisk::InternationalizedHost]),
        ("https://p%D0%B0ypal.com/", vec![LinkRisk::InternationalizedHost]),
        ("http://203.0.113.7/", vec![LinkRisk::IpAddress]),
        ("http://192.0.2.1", vec![LinkRisk::IpAddress]),
        ("http://[2001:db8::1]/", vec![LinkRisk::IpAddress]),
        // The hex and single-number forms a browser reads as 127.0.0.1.
        ("http://0x7f.1/", vec![LinkRisk::IpAddress]),
        ("http://2130706433/", vec![LinkRisk::IpAddress]),
    ];
    for (link, expected) in cases {
        assert_eq!(risks(link), expected, "{link}");
    }
}

#[test]
fn ordinary_links_carry_no_risk() {
    for link in [
        "https://www.paypal.com/account",
        "https://example.com/path?q=1#top",
        "http://1password.com/",
        "https://my-site.co.uk/a",
        "HTTPS://Example.COM/",
        "https://example.com./",
        "https://example.com/a@b",
    ] {
        assert_eq!(risks(link), [], "{link}");
    }
}

#[test]
fn mail_links_are_never_a_risk() {
    assert_eq!(href("mailto:someone@example.com").risks(["www.paypal.com"]), []);
}

#[test]
fn text_naming_another_site_is_a_risk() {
    let link = href("https://evil.example/login");
    for text in [
        "https://www.paypal.com/account",
        "www.paypal.com",
        "paypal.com",
        "PayPal.com/login",
        " https://paypal.com \n",
        "paypal.co.uk",
        "192.0.2.1",
        // As sentences put an address: in brackets or quotes, or with punctuation after it.
        "[https://www.paypal.com/signin]",
        "<https://paypal.com>",
        "“paypal.com”",
        "(paypal.com)",
        "paypal.com!",
        // Full stops of other scripts, which browsers read as dots in a host.
        "paypal．com",
        "www。paypal。com",
        // Invisible characters don't hide the host.
        "paypal\u{200B}.com",
        "www.pay\u{AD}pal.com",
        "\u{200E}https://paypal.com/",
    ] {
        assert_eq!(link.risks(["Sign in", text]), [LinkRisk::MismatchedText(text.trim().to_owned())], "{text}");
    }
}

#[test]
fn text_naming_the_same_site_or_no_site_is_no_risk() {
    for (link, text) in [
        // The same site, with or without its www, a path or a scheme.
        ("https://www.paypal.com/account", "paypal.com"),
        ("https://paypal.com/", "https://www.paypal.com"),
        ("https://www.paypal.com/account", "www.paypal.com/account"),
        // A newsletter's own click-tracking subdomain.
        ("https://click.e.company.com/t/abc", "www.company.com"),
        ("https://company.com/", "news.company.com"),
        // Words that aren't web addresses.
        ("https://nodejs.org/", "Node.js"),
        ("https://example.com/", "Click here"),
        ("https://example.com/", "View in browser"),
        ("https://example.com/", "e.g."),
        ("https://example.com/", "v1.2.3"),
        ("https://example.com/", "support@paypal.com"),
        ("https://example.com/", ""),
        ("https://example.com/", "ftp://paypal.com"),
    ] {
        assert_eq!(href(link).risks([text]), [], "{link} shown as {text}");
    }
}

#[test]
fn a_lookalike_host_never_matches_the_site_it_imitates() {
    assert_eq!(
        href("https://paypal.com.evil.example/").risks(["paypal.com"]),
        [LinkRisk::MismatchedText("paypal.com".into())]
    );
}

#[test]
fn hostile_text_is_read_in_one_pass() {
    let text = format!("{}paypal.com{}", "(".repeat(200_000), ")".repeat(200_000));
    assert_eq!(href("https://evil.example/").risks([text.as_str()]).len(), 1);
    let dots = ".".repeat(500_000);
    assert_eq!(href("https://evil.example/").risks([dots.as_str()]), []);
}

#[test]
fn a_check_holds_a_link_that_could_mislead_and_says_why() {
    assert_eq!(LinkCheck::of(&href("https://ore.example/a"), ["ore.example"]), None, "nothing to check");
    let check = LinkCheck::of(&href("https://bank.example@203.0.113.7/"), []).unwrap();
    assert_eq!(check.href().as_str(), "https://bank.example@203.0.113.7/");
    assert_eq!(
        check.reasons(),
        [
            "“bank.example” is only a user name here, not where the link goes.",
            "It goes to a bare network address rather than a named site.",
        ]
    );
    let check = LinkCheck::of(&href("https://xn--pypal-4ve.com/"), []).unwrap();
    assert_eq!(check.reasons(), ["Its site's name has letters that can pass for another's."]);
    let check = LinkCheck::of(&href("https://evil.example/login"), ["paypal.com"]).unwrap();
    assert_eq!(check.reasons(), ["The link reads “paypal.com” but goes to another site."]);
}
