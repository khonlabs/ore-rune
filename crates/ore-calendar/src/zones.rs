//! The world's zones a person picks from, as a second zone beside their own: one for each city
//! the IANA database names a zone for ("Asia/Bangkok"), from the copy of the database built into
//! Ore, so listing them reads nothing from the disk.

use std::sync::LazyLock;

/// The regions the database names cities' zones under. Its other names are kept for countries
/// ("US/Eastern") and fixed offsets ("Etc/GMT+7"), which no city goes by.
const REGIONS: [&str; 10] =
    ["Africa", "America", "Antarctica", "Arctic", "Asia", "Atlantic", "Australia", "Europe", "Indian", "Pacific"];

/// The city zone `name` is named for, in words: `Buenos Aires` for
/// `America/Argentina/Buenos_Aires`.
pub fn city(name: &str) -> String {
    let (_, city) = name.rsplit_once('/').unwrap_or(("", name));
    city.replace('_', " ")
}

/// Where the city zone `name` is named for is, widest first: `["America", "Argentina"]` for
/// `America/Argentina/Buenos_Aires`; none for a name of no region (`UTC`).
pub fn region(name: &str) -> Vec<String> {
    let Some((region, _)) = name.rsplit_once('/') else { return Vec::new() };
    region.split('/').map(|part| part.replace('_', " ")).collect()
}

/// The IANA name of every city's zone, by city, then region. A city named twice for the same
/// clocks, as an older name kept beside a newer one is (`America/Buenos_Aires`,
/// `America/Argentina/Buenos_Aires`), is listed once, by its longer name; two cities whose clocks
/// agree are each listed.
pub fn world_zones() -> &'static [&'static str] {
    static ZONES: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
        let mut zones: Vec<(String, &'static str)> = jiff_tzdb::available()
            .filter(|name| name.split_once('/').is_some_and(|(region, _)| REGIONS.contains(&region)))
            .map(|name| (city(name), name))
            .collect();
        // Longer names first among a city's, for the older, shorter ones to drop out after them.
        zones.sort_by(|(a_city, a), (b_city, b)| a_city.cmp(b_city).then(b.len().cmp(&a.len())).then(a.cmp(b)));
        zones.dedup_by(|(city, name), (kept_city, kept)| city == kept_city && same_clocks(name, kept));
        zones.sort();
        zones.into_iter().map(|(_, name)| name).collect()
    });
    &ZONES
}

/// Whether the zones named `a` and `b` keep the same clocks: their rules are the same.
fn same_clocks(a: &str, b: &str) -> bool {
    matches!((jiff_tzdb::get(a), jiff_tzdb::get(b)), (Some((_, a)), Some((_, b))) if a == b)
}

#[cfg(test)]
mod tests;
