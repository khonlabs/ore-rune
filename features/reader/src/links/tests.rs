use super::*;

fn href(raw: &str) -> Href {
    Href::parse(raw).unwrap()
}

#[test]
fn each_risk_says_why_the_link_deserves_a_look() {
    let check = |raw: &str, risks: Vec<LinkRisk>| LinkCheck { href: href(raw), risks }.reasons();
    assert_eq!(
        check(
            "https://bank.example@203.0.113.7/",
            vec![LinkRisk::Credentials("bank.example".into()), LinkRisk::IpAddress]
        ),
        [
            "“bank.example” is only a user name here, not where the link goes.",
            "It goes to a bare network address rather than a named site.",
        ]
    );
    assert_eq!(
        check("https://xn--pypal-4ve.com/", vec![LinkRisk::InternationalizedHost]),
        ["Its site's name has letters that can pass for another's."]
    );
    assert_eq!(
        check("https://evil.example/login", vec![LinkRisk::MismatchedText("paypal.com".into())]),
        ["The link reads “paypal.com” but goes to another site."]
    );
}
