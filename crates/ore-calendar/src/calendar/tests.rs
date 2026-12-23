use std::collections::BTreeMap;

use super::{Palette, Swatch};

/// A palette colour each of `ids` stands for.
fn colors(ids: &[&str]) -> BTreeMap<String, Swatch> {
    let swatch = Swatch { background: "#a4bdfc".to_owned(), foreground: "#1d1d1d".to_owned() };
    ids.iter().map(|&id| (id.to_owned(), swatch.clone())).collect()
}

#[test]
fn colours_come_in_the_services_order_each_called_as_its_pages_call_it() {
    let palette = Palette { events: colors(&["11", "2", "1", "8"]), calendars: colors(&["24", "9", "1"]) };
    let events: Vec<_> = palette.event_colors().iter().map(|color| (color.id, color.name)).collect();
    let named = [("1", Some("Lavender")), ("2", Some("Sage")), ("8", Some("Graphite")), ("11", Some("Tomato"))];
    assert_eq!(events, named);
    let calendars: Vec<_> = palette.calendar_colors().iter().map(|color| (color.id, color.name)).collect();
    assert_eq!(calendars, [("1", Some("Cocoa")), ("9", Some("Pistachio")), ("24", Some("Amethyst"))]);
}

#[test]
fn a_colour_added_since_has_no_name_and_comes_last() {
    let palette = Palette { events: colors(&["new", "0", "12", "3"]), calendars: BTreeMap::new() };
    let events: Vec<_> = palette.event_colors().iter().map(|color| (color.id, color.name)).collect();
    assert_eq!(events, [("0", None), ("3", Some("Grape")), ("12", None), ("new", None)]);
}
