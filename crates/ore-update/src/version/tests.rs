use super::*;

#[test]
fn a_version_reads_three_numbers_and_nothing_else() {
    assert_eq!(Version::parse("0.1.0"), Some(Version::new(0, 1, 0)));
    assert_eq!(Version::parse(" 12.0.3\n"), Some(Version::new(12, 0, 3)), "around it is space only");
    for text in ["", "1", "1.2", "1.2.3.4", "1.2.x", "v1.2.3", "1.-2.3", "1..3"] {
        assert_eq!(Version::parse(text), None, "{text:?}");
    }
}

#[test]
fn versions_compare_part_by_part_not_as_text() {
    let parse = |text| Version::parse(text).unwrap();
    assert!(parse("0.10.0") > parse("0.9.9"));
    assert!(parse("1.0.0") > parse("0.99.99"));
    assert!(parse("0.1.1") > parse("0.1.0"));
    assert_eq!(parse("0.1.0").to_string(), "0.1.0");
}
