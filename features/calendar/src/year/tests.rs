use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use ore_ui::{Contrast, PaneStyle, Theme};
use rune::Runtime;
use rune_kit::over;

use super::*;
use crate::CalendarChoice;
use crate::tests::{Host, click, contrast, element, host, settle, shown, shows, texts, turn_wheel, window};

/// The numbers drawn inside the element keyed `key`, in the order they read.
fn numbers_in(rt: &Runtime<Host>, key: &str) -> Vec<String> {
    let [x, y, width, height] = element(rt, key).rect;
    let inside = |[left, top, w, h]: [f32; 4]| {
        left >= x && top >= y && left + w <= x + width + 0.5 && top + h <= y + height + 0.5
    };
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting && inside(element.rect))
        .filter_map(|element| element.text)
        .filter(|text| text.parse::<u8>().is_ok())
        .collect()
}

/// Whether the whole of `month`, as "2026-12", shows on the page.
fn in_sight(rt: &Runtime<Host>, month: &str) -> bool {
    let [_, top, _, height] = element(rt, "year").rect;
    let key = format!("year-month-{month}");
    let months = rt.elements().into_iter().filter(|month| !month.exiting && month.key.as_deref() == Some(&key));
    months.map(|month| month.rect).any(|[_, y, _, h]| y >= top - 0.5 && y + h <= top + height + 0.5)
}

#[test]
fn the_year_fills_the_page_with_its_twelve_months_and_every_day_of_them() {
    let rt = window(host(Kind::Year));
    for month in 1..=12 {
        assert!(in_sight(&rt, &format!("2026-{month:02}")), "{month}");
    }
    assert!(!in_sight(&rt, "2025-12") && !in_sight(&rt, "2027-01"), "the years either side are a scroll away");
    for name in ["January", "2026", "December"] {
        assert!(shows(&rt, name), "{name}: {:?}", texts(&rt));
    }
    assert!(shown(&rt, "year-2026-02-28") && !shown(&rt, "year-2026-02-29"), "February's own days alone");
    assert!(shown(&rt, "year-2026-01-01") && shown(&rt, "year-2026-12-31"));
}

#[test]
fn the_wheel_scrolls_on_a_row_of_months_at_a_time_and_the_title_is_the_year_in_the_middle() {
    let mut rt = window(host(Kind::Year));
    let title = |rt: &Runtime<Host>| rt.state.half.browsing().page().title();
    turn_wheel(&mut rt, YEAR, 1);
    assert!(in_sight(&rt, "2026-05") && in_sight(&rt, "2027-04") && !in_sight(&rt, "2026-04"));
    assert_eq!(title(&rt), "2026");
    turn_wheel(&mut rt, YEAR, 1);
    assert!(in_sight(&rt, "2026-09") && in_sight(&rt, "2027-08"));
    assert_eq!(title(&rt), "2027");
    assert!(shows(&rt, "January") && shows(&rt, "2027"), "January says which year it starts");
    // On through the years, and back past the one it opened on.
    turn_wheel(&mut rt, YEAR, 4);
    assert_eq!(title(&rt), "2028");
    assert!(in_sight(&rt, "2028-01") && in_sight(&rt, "2028-12"));
    turn_wheel(&mut rt, YEAR, -12);
    assert_eq!(title(&rt), "2024");
    assert!(in_sight(&rt, "2024-01") && in_sight(&rt, "2024-12"));
}

#[test]
fn the_shades_of_the_years_in_sight_are_each_their_own_years() {
    let mut rt = window(host(Kind::Year));
    rt.update(|host, _| host.make_calendar_choice(CalendarChoice::BusyYear(true)));
    settle(&mut rt);
    turn_wheel(&mut rt, YEAR, 1);
    assert!(circle(&rt, date(2026, 12, 10)).a > 0.0 && circle(&rt, date(2027, 1, 1)).a > 0.0, "a holiday");
    assert_eq!(circle(&rt, date(2027, 1, 2)).a, 0.0);
}

#[test]
fn each_month_fills_out_six_weeks_with_the_days_either_side_which_stay_its_neighbours() {
    let rt = window(host(Kind::Year));
    // February 2026 starts on a Sunday: its Monday-first weeks run from 26 January to 8 March.
    let february = numbers_in(&rt, "year-month-2026-02");
    assert_eq!(february.len(), 6 * 7, "{february:?}");
    assert_eq!((february[0].as_str(), february[41].as_str()), ("26", "8"));
    let keyed = |key: &str| rt.elements().into_iter().filter(|element| element.key.as_deref() == Some(key)).count();
    assert_eq!(keyed("year-2026-01-26"), 1, "a day is a button in its own month alone");
}

#[test]
fn each_day_is_a_button_named_by_its_date() {
    let rt = window(host(Kind::Year));
    let today = element(&rt, "year-2026-12-08");
    assert_eq!((today.role, today.label.as_deref()), ("button", Some("Tue 8 Dec")));
    assert_eq!(element(&rt, "year-2026-12-12").label.as_deref(), Some("Sat 12 Dec"));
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
fn a_double_press_shows_the_day_pressed_though_its_list_moves_the_months_from_under_the_pointer() {
    // The last lands where the list opens, over the months of the last column.
    for day in [date(2026, 1, 15), date(2026, 6, 30), date(2026, 12, 11)] {
        let mut rt = window(host(Kind::Year));
        let key = format!("year-{day}");
        let before = element(&rt, &key).rect;
        let (x, y) = (before[0] + before[2] / 2.0, before[1] + before[3] / 2.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.1);
        rt.frame(0.1);
        assert_eq!(rt.state.half.browsing().aside(), &Aside::Day(day));
        assert_ne!(element(&rt, &key).rect, before, "the months made room for the list");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        let browsing = rt.state.half.browsing();
        assert_eq!((browsing.kind(), browsing.anchor(), browsing.picked()), (Kind::Day, day, None));
    }
}

#[test]
fn a_second_press_is_a_double_one_only_as_soon_as_the_person_has_double_presses_be() {
    // Half a second here, by the window's clock: how long the machine takes to draw is no part of it.
    for (apart, kind) in [(0.4, Kind::Day), (0.6, Kind::Year)] {
        let mut rt = window(host(Kind::Year));
        let [x, y, width, height] = element(&rt, "year-2026-06-30").rect;
        let (x, y) = (x + width / 2.0, y + height / 2.0);
        for _ in 0..2 {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(apart);
        }
        settle(&mut rt);
        assert_eq!(rt.state.half.browsing().kind(), kind, "{apart} s apart");
    }
}

#[test]
fn a_press_elsewhere_after_one_on_a_day_presses_what_is_there() {
    let mut rt = window(host(Kind::Year));
    click(&mut rt, "year-2026-12-11");
    click(&mut rt, "year-2026-06-15");
    let browsing = rt.state.half.browsing();
    assert_eq!((browsing.kind(), browsing.aside()), (Kind::Year, &Aside::Day(date(2026, 6, 15))));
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
fn the_months_go_as_many_across_as_make_their_days_numbers_largest() {
    assert_eq!(YearLayout::new([1000.0, 700.0]).columns, 4, "a window as usual");
    assert_eq!(YearLayout::new([1800.0, 500.0]).columns, 6, "wide and low");
    assert_eq!(YearLayout::new([700.0, 1000.0]).columns, 3, "narrow and tall");
    assert_eq!(YearLayout::new([400.0, 1400.0]).columns, 2);
    // Four across would leave two digits no room beside each other.
    assert_eq!(YearLayout::new([630.0, 690.0]).columns, 3, "beside the day's list");
    assert_eq!(YearLayout::new([150.0, 420.0]).columns, 1, "beside the list in the smallest window");
}

#[test]
fn a_page_too_short_for_the_year_scrolls_rather_than_crowd_its_weeks() {
    // The smallest window: the page scrolls, so its height doesn't take the months down to
    // three or four across.
    let short = YearLayout::new([472.0, 416.0]);
    assert_eq!((short.columns, short.cell[1]), (2, SMALLEST_WEEK), "{short:?}");

    let mut rt = window(host(Kind::Year));
    rt.set_viewport((720.0, 480.0), 1.0);
    settle(&mut rt);
    let (page, december) = (element(&rt, "year").rect, element(&rt, "year-month-2026-12").rect);
    let across = (page[2] / december[2]).round();
    assert!(12.0 / across * december[3] > page[3], "taller than the page: {page:?} {december:?}");
    let [first, second] = ["year-2026-12-07", "year-2026-12-14"].map(|day| element(&rt, day).rect[1]);
    assert!(second - first >= SMALLEST_WEEK, "a week no shorter than a line");
}

#[test]
fn a_year_too_tall_for_the_page_opens_on_the_month_the_person_is_in_and_keeps_the_day_listed_in_sight() {
    let mut rt = window(host(Kind::Week));
    rt.set_viewport((720.0, 480.0), 1.0);
    settle(&mut rt);
    rt.update(|host, _| {
        host.half.browsing_mut().show(Kind::Year);
    });
    settle(&mut rt);
    assert!(in_sight(&rt, "2026-12"), "today's, though the last");

    turn_wheel(&mut rt, YEAR, -4);
    assert!(!in_sight(&rt, "2026-12"));
    rt.update(crate::header::go_to_today);
    settle(&mut rt);
    settle(&mut rt);
    assert!(in_sight(&rt, "2026-12"), "Today brings it back");

    while !in_sight(&rt, "2026-02") {
        turn_wheel(&mut rt, YEAR, -1);
    }
    click(&mut rt, "year-2026-02-10");
    settle(&mut rt);
    assert!(shown(&rt, "aside") && in_sight(&rt, "2026-02"), "beside its list, in fewer columns");
}

#[test]
fn a_days_number_keeps_its_size_while_it_fits_and_shrinks_no_further_than_reads() {
    let ui = Theme::ore().scheme(false, Contrast::Standard, PaneStyle::Separate).kit.ty.ui;
    let roomy = YearLayout::new([1200.0, 900.0]);
    assert_eq!((roomy.number(ui).size, roomy.circle()), (ui.size, DAY_NUMBER), "{roomy:?}");
    assert!(roomy.around_circle()[0] > 0.0, "the names stand in to the days under them");
    assert_eq!(YearLayout::new([1000.0, 700.0]).number(ui).size, ui.size, "a window as usual");
    let tight = YearLayout::new([630.0, 690.0]);
    assert!((SMALLEST_NUMBER..ui.size).contains(&tight.number(ui).size), "{tight:?}");
    assert!(tight.circle() < DAY_NUMBER);
    let nothing = YearLayout::new([0.0, 0.0]);
    assert_eq!((nothing.number(ui).size, nothing.circle()), (SMALLEST_NUMBER, 0.0), "nothing to lay out yet");
}

/// What day `day`'s circle is filled with.
fn circle(rt: &Runtime<Host>, day: Date) -> rune::Color {
    element(rt, &format!("year-{day}")).fill
}

#[test]
fn a_day_is_pressed_and_shows_it_is_from_anywhere_in_its_room_not_from_its_circle_alone() {
    let mut rt = window(host(Kind::Year));
    let [friday, saturday] = ["year-2026-12-11", "year-2026-12-12"].map(|day| element(&rt, day).rect);
    let [x, y, width, height] = friday;
    let beside = ((x + width + saturday[0]) / 2.0 - 1.0, y + height / 2.0);
    assert!(beside.0 > x + width, "past the circle");
    rt.pointer_move(beside.0, beside.1);
    settle(&mut rt);
    assert!(element(&rt, "year-2026-12-11").effective_fill.is_some_and(|fill| fill.a > 0.0));
    rt.pointer_down(beside.0, beside.1);
    rt.pointer_up(beside.0, beside.1);
    settle(&mut rt);
    assert_eq!(rt.state.half.browsing().aside(), &Aside::Day(date(2026, 12, 11)));
}

#[test]
fn each_day_is_shaded_by_how_busy_it_is_once_chosen_and_a_free_day_is_not() {
    let mut rt = window(host(Kind::Year));
    let accent = rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit.c.bg_accent;
    let busy = crate::busyness::count(&rt.state.store, date(2026, 12, 1), date(2026, 12, 31), &TimeZone::UTC, true);
    assert_eq!(circle(&rt, date(2026, 12, 10)).a, 0.0, "the year is plain until the person chooses otherwise");
    rt.update(|host, _| host.make_calendar_choice(CalendarChoice::BusyYear(true)));
    settle(&mut rt);
    for day in [date(2026, 12, 10), date(2026, 12, 11)] {
        let heat = Heat::of(busy[&day]).expect("a day with events");
        assert_eq!(circle(&rt, day), accent.alpha(heat.alpha()), "{day}");
    }
    assert!(!busy.contains_key(&date(2026, 12, 14)));
    assert_eq!(circle(&rt, date(2026, 12, 14)).a, 0.0, "a free day stays plain");

    let shade = circle(&rt, date(2026, 12, 11));
    click(&mut rt, "year-2026-12-11");
    assert_eq!(circle(&rt, date(2026, 12, 11)), shade, "as busy with its list open beside the year");
}

#[test]
fn a_days_number_reads_on_every_shade_in_either_appearance() {
    let theme = Theme::ore();
    for dark in [false, true] {
        let scheme = theme.scheme(dark, Contrast::Standard, PaneStyle::Separate);
        let c = &scheme.kit.c;
        // The page is of the panes' lightness or the window's, as the person has its panes meet.
        for page in [c.bg_base, scheme.ground()] {
            for heat in [Heat::One, Heat::Two, Heat::Few, Heat::Many] {
                let hovered = over(c.hover, c.bg_accent.alpha(heat.alpha()));
                let reads = contrast(c.text_base, over(hovered, page));
                assert!(reads >= 4.5, "{heat:?}, dark: {dark}: {reads:.2}");
            }
        }
    }
}
