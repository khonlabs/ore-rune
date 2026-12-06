use jiff::civil::date;

use super::*;
use crate::tests::{click, element, host, settle, shown, shows, texts, window};

#[test]
fn the_year_lays_out_its_twelve_months_and_every_day_of_them() {
    let rt = window(host(Kind::Year));
    for month in 1..=12 {
        assert!(shown(&rt, &format!("year-month-2026-{month:02}")), "{month}");
    }
    for name in ["January", "December", "Free", "Busy"] {
        assert!(shows(&rt, name), "{name}: {:?}", texts(&rt));
    }
    assert!(shown(&rt, "year-2026-02-28") && !shown(&rt, "year-2026-02-29"), "February's own days alone");
    assert!(shown(&rt, "year-2026-12-31") && !shown(&rt, "year-2027-01-01"));
}

#[test]
fn each_day_says_how_much_of_it_is_taken() {
    let rt = window(host(Kind::Year));
    assert_eq!(element(&rt, "year-2026-12-08").label.as_deref(), Some("Tue 8 Dec, About an hour taken"));
    assert_eq!(element(&rt, "year-2026-12-10").label.as_deref(), Some("Thu 10 Dec, About 8 hours taken"));
    assert_eq!(element(&rt, "year-2026-12-09").label.as_deref(), Some("Wed 9 Dec, Free"), "declined takes none");
}

#[test]
fn a_press_on_a_day_lists_it_beside_the_year_and_a_double_press_shows_it() {
    let mut rt = window(host(Kind::Year));
    click(&mut rt, "year-2026-12-10");
    assert_eq!(rt.state.half.browsing().aside(), &Aside::Day(date(2026, 12, 10)));
    assert!(shown(&rt, "aside") && shows(&rt, "Offsite"));

    rt.click("year-2026-12-11");
    rt.click("year-2026-12-11");
    settle(&mut rt);
    let browsing = rt.state.half.browsing();
    assert_eq!((browsing.kind(), browsing.anchor()), (Kind::Day, date(2026, 12, 11)));
    assert_eq!(rt.state.kept, [Kind::Day]);
}

#[test]
fn a_months_name_shows_the_month() {
    let mut rt = window(host(Kind::Year));
    click(&mut rt, "year-month-2026-03-name");
    let browsing = rt.state.half.browsing();
    assert_eq!((browsing.kind(), browsing.anchor()), (Kind::Month, date(2026, 3, 1)));
    assert_eq!(rt.state.kept, [Kind::Month]);
}

#[test]
fn the_months_go_as_many_across_as_make_their_days_largest() {
    assert_eq!(YearLayout::new([1000.0, 700.0]).columns, 4, "a window as usual");
    assert_eq!(YearLayout::new([1800.0, 500.0]).columns, 6, "wide and low");
    assert_eq!(YearLayout::new([700.0, 1000.0]).columns, 3, "narrow and tall");
    assert_eq!(YearLayout::new([400.0, 1400.0]).columns, 2);
    let layout = YearLayout::new([1000.0, 700.0]);
    assert!(layout.day > 20.0 && (10.0..=20.0).contains(&layout.number), "{layout:?}");
    assert_eq!(YearLayout::new([0.0, 0.0]).day, 0.0, "nothing to lay out yet");
}

#[test]
fn a_day_is_shaded_in_steps_of_two_hours_and_its_shade_said_in_words() {
    assert_eq!([0, 1, 119, 120, 239, 240, 359, 360, 900].map(level), [0, 1, 1, 2, 2, 3, 3, 4, 4]);
    assert_eq!(taken(0), "Free");
    assert_eq!(taken(15), "About an hour taken");
    assert_eq!(taken(89), "About an hour taken");
    assert_eq!(taken(150), "About 3 hours taken");
}
