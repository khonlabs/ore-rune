use super::*;
use crate::time::zone_named;

fn listed(name: &str) -> bool {
    world_zones().contains(&name)
}

#[test]
fn a_zone_reads_as_its_city_and_where_the_city_is() {
    assert_eq!(city("America/Argentina/Buenos_Aires"), "Buenos Aires");
    assert_eq!(region("America/Argentina/Buenos_Aires"), ["America", "Argentina"]);
    assert_eq!(city("Asia/Bangkok"), "Bangkok");
    assert_eq!(region("Asia/Bangkok"), ["Asia"]);
    assert_eq!(city("UTC"), "UTC");
    assert!(region("UTC").is_empty());
}

#[test]
fn the_world_lists_its_cities_by_name_and_no_country_or_offset() {
    let zones = world_zones();
    assert!(zones.len() > 300, "the world's cities, not a handful: {}", zones.len());
    for name in ["Asia/Bangkok", "Europe/London", "America/New_York", "Australia/Sydney", "Pacific/Auckland"] {
        assert!(listed(name), "{name}");
    }
    for name in ["US/Eastern", "Etc/GMT+7", "UTC", "Japan"] {
        assert!(!listed(name), "{name} is no city");
    }
    let cities: Vec<String> = zones.iter().map(|name| city(name)).collect();
    assert!(cities.is_sorted(), "by city");
}

#[test]
fn a_city_named_twice_for_the_same_clocks_is_listed_once_by_its_longer_name() {
    assert!(listed("America/Argentina/Buenos_Aires"));
    assert!(!listed("America/Buenos_Aires"), "the older name for the same city and clocks");
    // Cities whose clocks agree are still each a city of their own.
    assert!(listed("Asia/Phnom_Penh") && listed("Asia/Bangkok"));
}

#[test]
fn each_zone_listed_is_one_this_machine_reads() {
    for name in ["Asia/Bangkok", "America/Argentina/Buenos_Aires", "Asia/Kolkata"] {
        assert!(listed(name) && zone_named(name).is_some(), "{name}");
    }
}
