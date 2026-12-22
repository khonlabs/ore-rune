use super::*;

#[test]
fn ids_compare_bare_and_without_case() {
    assert_eq!(bare(" <Logo@X> "), "Logo@X");
    assert_eq!(normalized("<Logo@X>"), "logo@x");
}

#[test]
fn finds_every_cid_reference() {
    let html = r#"<img src="cid:Logo@X"><img src='CID:part%201@ore'><div style="background:url(cid:bg@x)">cid:</div>"#;
    let ids = referenced(html);
    assert_eq!(ids, ["logo@x", "part 1@ore", "bg@x"].into_iter().map(str::to_owned).collect());
    assert!(referenced("no references: none").is_empty());
}

#[test]
fn finds_references_written_in_character_references() {
    let html = r#"<td style="background: url(&quot;cid:hero&quot;)"><img src="cid:a&amp;b@x"><img src="cid:c&d">"#;
    assert_eq!(referenced(html), ["hero", "a&b@x", "c&d"].into_iter().map(str::to_owned).collect());
}
