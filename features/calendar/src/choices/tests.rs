use jiff::civil::Weekday;

use super::*;

fn languages(tags: &[&str]) -> Vec<String> {
    tags.iter().map(|tag| (*tag).to_owned()).collect()
}

#[test]
fn each_choice_is_taken_in_and_the_rest_keep_their_defaults() {
    let mut choices = CalendarChoices::default();
    assert_eq!(choices, CalendarChoices::DEFAULT);
    choices.apply(CalendarChoice::WeekStart(WeekStart::Monday));
    choices.apply(CalendarChoice::Weekends(false));
    choices.apply(CalendarChoice::SecondZone(Some("Europe/London".to_owned())));
    choices.apply(CalendarChoice::HourHeight(HourHeight::nearest(64)));
    assert_eq!(choices.week_start, WeekStart::Monday);
    assert!(!choices.weekends);
    assert_eq!(choices.second_zone.as_deref(), Some("Europe/London"));
    assert_eq!(choices.hour_height.whole(), 64);
    assert!(choices.declined && !choices.week_numbers, "the others are as they were");
    assert_eq!(choices.working_hours, WorkingHours::DEFAULT);
}

#[test]
fn week_starts_are_known_by_the_names_they_are_kept_under() {
    for start in WeekStart::ALL {
        assert_eq!(WeekStart::named(start.name()), Some(start));
    }
    assert_eq!(WeekStart::named("friday"), None);
}

#[test]
fn the_systems_week_starts_as_the_region_of_its_language_starts_it() {
    let system = WeekStart::System;
    assert_eq!(system.weekday(&languages(&["th-TH"])), Weekday::Sunday);
    assert_eq!(system.weekday(&languages(&["en-US", "de-DE"])), Weekday::Sunday);
    assert_eq!(system.weekday(&languages(&["en-GB"])), Weekday::Monday);
    assert_eq!(system.weekday(&languages(&["zh-Hant-TW"])), Weekday::Sunday, "past the script, to the region");
    assert_eq!(system.weekday(&languages(&["ar-EG"])), Weekday::Saturday);
    assert_eq!(system.weekday(&languages(&["dv-MV"])), Weekday::Friday);
    assert_eq!(system.weekday(&languages(&["en_us"])), Weekday::Sunday, "as POSIX writes it");
    assert_eq!(system.weekday(&languages(&["es-419"])), Weekday::Monday);
    assert_eq!(system.weekday(&languages(&["fr", "en-CA"])), Weekday::Sunday, "the first tag with a region");
    assert_eq!(system.weekday(&languages(&["fr"])), Weekday::Monday, "the world's, with no region");
    assert_eq!(system.weekday(&[]), Weekday::Monday);
}

#[test]
fn a_chosen_week_start_holds_whatever_the_language() {
    let thai = languages(&["th-TH"]);
    assert_eq!(WeekStart::Monday.weekday(&thai), Weekday::Monday);
    assert_eq!(WeekStart::Saturday.weekday(&thai), Weekday::Saturday);
    assert_eq!(WeekStart::Sunday.weekday(&languages(&["en-GB"])), Weekday::Sunday);
}

#[test]
fn working_hours_stay_within_the_day_and_end_after_they_start() {
    let hours = WorkingHours::DEFAULT;
    assert_eq!((hours.start(), hours.end()), (8, 18));
    assert!(hours.holds(8) && hours.holds(17) && !hours.holds(18) && !hours.holds(7));

    let late = hours.starting(20);
    assert_eq!((late.start(), late.end()), (20, 21), "the end moves after the new start");
    let early_end = hours.ending(6);
    assert_eq!((early_end.start(), early_end.end()), (8, 9), "an end before the start can't be");
    let whole = WorkingHours::new(30, 99);
    assert_eq!((whole.start(), whole.end()), (23, 24));
    assert_eq!(WorkingHours::new(0, 24).end(), 24);
}

#[test]
fn an_hour_is_one_of_the_steps_and_zooms_through_them() {
    assert_eq!(HourHeight::nearest(50).whole(), 48);
    assert_eq!(HourHeight::nearest(52).whole(), 48, "the shorter of two as close");
    assert_eq!(HourHeight::nearest(0).whole(), 32);
    assert_eq!(HourHeight::nearest(500).whole(), 96);

    let actual = HourHeight::ACTUAL_SIZE;
    assert!(actual.is_actual_size());
    assert_eq!(actual.taller().map(HourHeight::whole), Some(56));
    assert_eq!(actual.shorter().map(HourHeight::whole), Some(40));
    assert_eq!(HourHeight::nearest(96).taller(), None);
    assert_eq!(HourHeight::nearest(32).shorter(), None);
    assert!((actual.points() - 48.0).abs() < f32::EPSILON);
}
