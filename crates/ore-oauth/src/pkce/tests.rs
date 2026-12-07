use super::*;

#[test]
fn the_challenge_is_the_verifiers_sha256_as_rfc_7636_shows() {
    // RFC 7636, appendix B.
    let pkce = Pkce::from_verifier(Secret::new("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"));
    assert_eq!(pkce.challenge(), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
}

#[test]
fn each_verifier_is_new_and_43_url_safe_characters() {
    let (one, other) = (Pkce::new(), Pkce::new());
    assert_ne!(one.verifier(), other.verifier());
    let verifier = one.verifier().expose();
    assert_eq!(verifier.len(), 43);
    assert!(verifier.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
}
