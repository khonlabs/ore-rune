use super::{ZONES, iana_name};
use crate::time::zone_named;

#[test]
fn every_name_is_a_zone_known_here() {
    for (windows, iana) in ZONES {
        assert!(zone_named(iana).is_some(), "{windows} is {iana}");
    }
}

#[test]
fn a_name_is_found_however_it_is_capitalized() {
    assert_eq!(iana_name("SE Asia Standard Time"), Some("Asia/Bangkok"));
    assert_eq!(iana_name("w. europe standard time"), Some("Europe/Berlin"));
    assert_eq!(iana_name("Bangkok"), None);
}
