use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_calendar::calendar::CalendarId;
use ore_calendar::store::EventPage;
use ore_calendar::time::{EventTime, Window, zone_named};
use rune::{Key, KeyEvent, Mods, PhysicalInput, Runtime};

use super::*;
use crate::Kind;
use crate::tests::{
    Host, OWN, at, carry, click, element, host, let_go, meeting, painted, settle, shown, time_of, window,
};

/// How far down the hours are scrolled, in hours: how far up their days moved with them.
fn top_hour(rt: &Runtime<Host>) -> f32 {
    element(rt, "day-columns").scrolled[1] / rt.state.choices.hour_height.points()
}

fn slot(start: i32, end: i32) -> Slot {
    Slot { start, end, column: 0, span: 1, columns: 1 }
}

#[test]
fn the_grid_opens_an_hour_before_now_on_today_and_at_the_working_day_elsewhere() {
    let rt = window(host(Kind::Week));
    assert_eq!(top_hour(&rt), 9.0, "10:30 now");

    let mut later = host(Kind::Week);
    later.half.browsing_mut().step(1);
    let rt = window(later);
    assert_eq!(top_hour(&rt), 8.0, "the working day starts at 08:00");
}

#[test]
fn the_grid_opens_where_the_person_left_it() {
    let left = host(Kind::Week);
    left.half.seen.top_hour.set(Some(4.0));
    let rt = window(left);
    assert_eq!(top_hour(&rt), 4.0, "not an hour before now");
}

#[test]
fn a_second_zone_reads_the_hours_on_its_own_clock_minutes_and_all() {
    let day = date(2026, 12, 9);
    let bangkok = zone_named("Asia/Bangkok").unwrap();
    assert_eq!(there(9, day, &TimeZone::UTC, &bangkok), "16:00");
    let kolkata = zone_named("Asia/Kolkata").unwrap();
    assert_eq!(there(9, day, &TimeZone::UTC, &kolkata), "14:30");
}

#[test]
fn a_short_event_is_drawn_tall_enough_for_its_title() {
    assert_eq!(height([540, 600], 48.0), 48.0 - GAP);
    for hour in [24.0, 48.0, 96.0] {
        let shortest = height(drawn_minutes([540, 545], least_minutes(hour)), hour);
        assert!((chips::ONE_LINE..chips::ONE_LINE + 2.0).contains(&shortest), "{shortest} at {hour} an hour");
    }
}

#[test]
fn events_just_before_midnight_show_whole_side_by_side() {
    let mut late = host(Kind::Week);
    let events = vec![
        meeting(OWN, "Backup", "2026-12-09T23:45:00Z", "2026-12-09T23:50:00Z"),
        meeting(OWN, "Check", "2026-12-09T23:50:00Z", "2026-12-10T00:00:00Z"),
    ];
    late.store.apply_events(EventPage { calendar: OWN, events, removed: Vec::new(), listing: None });
    let rt = window(late);
    let wednesday = date(2026, 12, 9);
    let [_, top, _, tall] = element(&rt, &format!("hours-{wednesday}")).rect;
    let [backup, check] =
        ["Backup", "Check"].map(|name| element(&rt, &when::event_key_on(&id(OWN, name), wednesday)).rect);
    for [_, y, _, h] in [backup, check] {
        assert!(h >= chips::ONE_LINE && y + h <= top + tall + 0.5, "{y} {h} in {top} {tall}");
    }
    assert!(backup[0] + backup[2] <= check[0], "{backup:?} {check:?}");
}

#[test]
fn scrolling_the_hours_draws_nothing_again() {
    let mut rt = window(host(Kind::Week));
    // Debug builds draw again now and then, to check that nothing would have changed.
    rt.check_live_only(false);
    let [x, y, _, h] = element(&rt, "hours").rect;
    let built = rt.present_view_commits();
    // Over the ruler, where nothing shows that the pointer is on it.
    let scroll = |rt: &mut Runtime<Host>| {
        rt.wheel(x + 1.0, y + h / 2.0, 2.0);
        rt.frame(1.0 / 60.0);
    };
    // The scroll bar comes in as a scroll starts.
    (0..5).for_each(|_| scroll(&mut rt));
    let drawn = painted(&rt);
    for _ in 0..5 {
        let before = top_hour(&rt);
        scroll(&mut rt);
        assert!(top_hour(&rt) < before, "scrolled back");
    }
    assert_eq!([rt.present_view_commits(), painted(&rt)], [built, drawn]);
}

#[test]
fn overlapping_events_share_the_day_less_the_room_kept_to_press_it() {
    let half = Slot { columns: 2, ..slot(540, 600) };
    let [width, _] = block_size(&half, 48.0, 208.0);
    assert_eq!(width, (208.0 - TRAILING_ROOM) / 2.0 - GAP);
}

fn id(calendar: CalendarId, remote: &str) -> EventId {
    EventId { calendar, event: remote.into(), instance: None }
}

/// Where the event drawn as `id` on `day` is, in the window: its first line's middle.
fn grab(rt: &Runtime<Host>, id: &EventId, day: Date) -> (f32, f32) {
    let [x, y, w, _] = element(rt, &when::event_key_on(id, day)).rect;
    (x + w / 2.0, y + 3.0)
}

/// Where minute `minute` of `day`'s hours is, in the window, in the middle of its column.
fn hours_at(rt: &Runtime<Host>, day: Date, minute: i32) -> (f32, f32) {
    let [x, y, w, _] = element(rt, &format!("hours-{day}")).rect;
    (x + w / 2.0, y + minute as f32 / 60.0 * rt.state.choices.hour_height.points())
}

fn utc(start: &str, end: &str) -> EventTime {
    EventTime::timed(at(start), at(end), Some("UTC"))
}

/// The time of the event open in the editor.
fn editing(rt: &Runtime<Host>) -> EventTime {
    rt.state.half.editor.editor().expect("the editor is open").draft().event().time.clone()
}

#[test]
fn an_event_dragged_across_a_day_and_down_the_hours_moves_there_once_let_go() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    let (tuesday, wednesday) = (date(2026, 12, 8), date(2026, 12, 9));
    let at_standup = grab(&rt, &standup, tuesday);
    let day = element(&rt, &format!("hours-{tuesday}")).rect[2];
    let by = [day, rt.state.choices.hour_height.points() / 2.0];
    carry(&mut rt, at_standup, by);
    assert!(shown(&rt, &format!("lifted-{wednesday}")), "its ghost on Wednesday, half an hour on");
    assert!(!shown(&rt, &format!("lifted-{tuesday}")));
    assert_eq!(time_of(&rt, &standup), utc("2026-12-08T09:00:00Z", "2026-12-08T09:15:00Z"), "not moved yet");

    let_go(&mut rt, at_standup, by);
    assert_eq!(time_of(&rt, &standup), utc("2026-12-09T09:30:00Z", "2026-12-09T09:45:00Z"));
    assert_eq!(rt.state.half.browsing().picked(), Some(&standup), "picked where it landed");
    assert!(!shown(&rt, &format!("lifted-{wednesday}")));
}

#[test]
fn a_press_that_trembles_over_the_line_between_days_is_still_a_press() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    let tuesday = date(2026, 12, 8);
    let [x, y, _, _] = element(&rt, &when::event_key_on(&standup, tuesday)).rect;
    let (from, by) = ((x + 1.0, y + 3.0), [-3.0, 0.0]);
    carry(&mut rt, from, by);
    assert!(!rt.state.half.dragging.is_carrying());
    let_go(&mut rt, from, by);
    assert_eq!(time_of(&rt, &standup), utc("2026-12-08T09:00:00Z", "2026-12-08T09:15:00Z"));
}

/// Changes the account's own calendar as syncing it would: `events` as they are now, `removed` gone.
fn sync(rt: &mut Runtime<Host>, events: Vec<ore_calendar::Event>, removed: Vec<EventId>) {
    rt.update(|host, _| {
        host.store.apply_events(ore_calendar::store::EventPage { calendar: OWN, events, removed, listing: None });
        crate::follow(host);
    });
    settle(rt);
}

#[test]
fn an_event_moved_or_deleted_elsewhere_while_it_is_carried_takes_the_drag_as_it_is_now() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    let tuesday = date(2026, 12, 8);
    let at_standup = grab(&rt, &standup, tuesday);
    let by = [0.0, rt.state.choices.hour_height.points()];
    carry(&mut rt, at_standup, by);
    // An hour later there: the hour it is carried goes on from it.
    let later = crate::tests::meeting(OWN, "Standup", "2026-12-08T10:00:00Z", "2026-12-08T10:30:00Z");
    sync(&mut rt, vec![later], Vec::new());
    let_go(&mut rt, at_standup, by);
    assert_eq!(time_of(&rt, &standup), utc("2026-12-08T11:00:00Z", "2026-12-08T11:30:00Z"));

    let at_standup = grab(&rt, &standup, tuesday);
    carry(&mut rt, at_standup, by);
    sync(&mut rt, Vec::new(), vec![standup.clone()]);
    assert!(!shown(&rt, &format!("lifted-{tuesday}")), "nothing left to carry");
    let_go(&mut rt, at_standup, by);
    assert_eq!(rt.state.half.dragging, dragging::Dragging::Still);
    assert_eq!(rt.state.store.occurrence(&standup), None);
}

#[test]
fn an_event_carried_to_the_hours_edge_scrolls_them_on_and_lands_under_the_pointer() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    let tuesday = date(2026, 12, 8);
    // The hours open at nine, on Standup.
    let [_, top, _, _] = element(&rt, HOURS).rect;
    let at_standup = grab(&rt, &standup, tuesday);
    let by = [0.0, top + 4.0 - at_standup.1];
    let first_seen = hours_under(&rt, tuesday, top);
    carry(&mut rt, at_standup, by);
    rt.pointer_move(at_standup.0, at_standup.1 + by[1] - 1.0);
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert!(hours_under(&rt, tuesday, top) < first_seen - 120, "the early morning scrolled down");
    let_go(&mut rt, at_standup, by);
    let EventTime::Timed { start, .. } = time_of(&rt, &standup) else { panic!("still at a time") };
    let landed = start.duration_since(at("2026-12-08T00:00:00Z")).as_mins() as i32;
    let pointer = hours_under(&rt, tuesday, at_standup.1 + by[1]);
    assert!((landed - pointer).abs() <= 15, "at minute {landed}, the pointer over {pointer}");
}

/// The minute of `day`'s hours at `y` in the window.
fn hours_under(rt: &Runtime<Host>, day: Date, y: f32) -> i32 {
    let [_, top, _, _] = element(rt, &format!("hours-{day}")).rect;
    ((y - top) / rt.state.choices.hour_height.points() * 60.0) as i32
}

#[test]
fn an_event_carried_past_the_pages_edge_holds_at_its_last_day() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    let (tuesday, sunday) = (date(2026, 12, 8), date(2026, 12, 13));
    let at_standup = grab(&rt, &standup, tuesday);
    let day = element(&rt, &format!("hours-{tuesday}")).rect[2];
    let by = [10.0 * day, 0.0];
    carry(&mut rt, at_standup, by);
    assert!(shown(&rt, &format!("lifted-{sunday}")), "its ghost on Sunday, the page's last day: not out of sight");
    let_go(&mut rt, at_standup, by);
    assert_eq!(time_of(&rt, &standup), utc("2026-12-13T09:00:00Z", "2026-12-13T09:15:00Z"), "where its ghost was");
}

#[test]
fn a_ghost_keeps_the_place_of_the_event_held_where_it_starts_and_else_spans_the_day() {
    let held = Slot { column: 1, columns: 3, ..slot(540, 600) };
    assert_eq!(ghost_slot([540, 645], Some(held)), Slot { end: 645, ..held }, "made longer: in its place");
    assert_eq!(ghost_slot([570, 630], Some(held)), slot(570, 630), "moved: across the day");
    assert_eq!(ghost_slot([570, 630], None), slot(570, 630), "carried to another day");
}

#[test]
fn an_events_bottom_edge_makes_it_longer_and_its_details_close_for_the_drag() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    let [x, y, w, h] = element(&rt, &format!("{}-end", when::event_key_on(&standup, date(2026, 12, 8)))).rect;
    let edge = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(edge.0, edge.1);
    rt.pointer_down(edge.0, edge.1);
    rt.pointer_up(edge.0, edge.1);
    settle(&mut rt);
    assert_eq!(rt.state.half.browsing().details(), Some(&standup), "a still press there opens it as anywhere");
    let by = [0.0, 0.75 * rt.state.choices.hour_height.points()];
    carry(&mut rt, edge, by);
    assert_eq!(rt.state.half.browsing().details(), None, "out of the way of the drag");
    let_go(&mut rt, edge, by);
    assert_eq!(time_of(&rt, &standup), utc("2026-12-08T09:00:00Z", "2026-12-08T10:00:00Z"));
}

#[test]
fn a_drag_across_empty_hours_draws_a_new_event_and_a_press_places_one_in_the_quick_editor() {
    let mut rt = window(host(Kind::Week));
    let thursday = date(2026, 12, 10);
    let one = hours_at(&rt, thursday, 13 * 60 + 5);
    let by = [0.0, 1.4 * rt.state.choices.hour_height.points()];
    carry(&mut rt, one, by);
    assert!(shown(&rt, &format!("lifted-{thursday}")), "the event drawn so far");
    let_go(&mut rt, one, by);
    assert_eq!(editing(&rt), utc("2026-12-10T13:00:00Z", "2026-12-10T14:30:00Z"), "every quarter hour touched");
    assert!(rt.state.half.editor.is_quick(), "named where it was drawn");

    let (x, y) = hours_at(&rt, thursday, 16 * 60 + 20);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(!rt.state.half.editor.is_open(), "a press elsewhere only lets the one drawn go");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(
        editing(&rt),
        utc("2026-12-10T16:15:00Z", "2026-12-10T17:15:00Z"),
        "from the quarter hour pressed, as long as events usually are"
    );
    assert!(rt.state.half.editor.is_quick());
}

#[test]
fn a_press_on_empty_hours_with_an_events_details_open_only_closes_them() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    click(&mut rt, &when::event_key_on(&standup, date(2026, 12, 8)));
    assert_eq!(rt.state.half.browsing().details(), Some(&standup));
    let (x, y) = hours_at(&rt, date(2026, 12, 10), 15 * 60);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.half.browsing().details(), None);
    assert_eq!(rt.state.half.browsing().picked(), None, "let go of");
    assert!(!rt.state.half.editor.is_open(), "no new event for it");
}

#[test]
fn an_events_top_edge_makes_it_start_earlier_and_keeps_its_end() {
    let mut rt = window(host(Kind::Week));
    let late = id(OWN, "Late call");
    let key = format!("{}-start", when::event_key_on(&late, date(2026, 12, 11)));
    let [x, y, w, h] = element(&rt, &key).rect;
    let edge = (x + w / 2.0, y + h / 2.0);
    let by = [0.0, -rt.state.choices.hour_height.points()];
    carry(&mut rt, edge, by);
    let_go(&mut rt, edge, by);
    assert_eq!(time_of(&rt, &late), utc("2026-12-11T22:00:00Z", "2026-12-12T01:00:00Z"));
    assert!(
        !shown(&rt, &format!("{}-start", when::event_key_on(&id(OWN, "Standup"), date(2026, 12, 8)))),
        "a quarter hour's block keeps its top to move it by"
    );
    assert!(
        !shown(&rt, &format!("{}-start", when::event_key_on(&late, date(2026, 12, 12)))),
        "nor does it start on the day after"
    );
}

#[test]
fn an_event_dragged_with_option_held_adds_a_copy_there_and_stays() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    let (tuesday, thursday) = (date(2026, 12, 8), date(2026, 12, 10));
    let at_standup = grab(&rt, &standup, tuesday);
    let day = element(&rt, &format!("hours-{tuesday}")).rect[2];
    let by = [2.0 * day, 0.0];
    rt.physical_input(PhysicalInput::Modifiers(Mods::ALT));
    carry(&mut rt, at_standup, by);
    rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    assert!(shown(&rt, &format!("lifted-{thursday}")), "the copy's ghost");
    let_go(&mut rt, at_standup, by);
    assert_eq!(time_of(&rt, &standup), utc("2026-12-08T09:00:00Z", "2026-12-08T09:15:00Z"), "the event stays");
    let window = Window::days(thursday, thursday, &TimeZone::UTC);
    let copies: Vec<_> = rt
        .state
        .store
        .occurrences(window, &TimeZone::UTC)
        .into_iter()
        .filter(|occurrence| occurrence.event.title == "Standup")
        .collect();
    assert_eq!(copies.len(), 1, "a copy on Thursday");
    assert_eq!(copies[0].time, utc("2026-12-10T09:00:00Z", "2026-12-10T09:15:00Z"));
}

#[test]
fn escape_puts_back_what_is_dragged_and_a_still_press_still_opens_the_details() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    let tuesday = date(2026, 12, 8);
    let at_standup = grab(&rt, &standup, tuesday);
    let by = [0.0, rt.state.choices.hour_height.points()];
    carry(&mut rt, at_standup, by);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    let_go(&mut rt, at_standup, by);
    assert_eq!(time_of(&rt, &standup), utc("2026-12-08T09:00:00Z", "2026-12-08T09:15:00Z"));
    assert_eq!(rt.state.half.dragging, dragging::Dragging::Still);

    click(&mut rt, &when::event_key_on(&standup, tuesday));
    assert_eq!(rt.state.half.browsing().details(), Some(&standup));
}

#[test]
fn an_event_the_person_may_not_change_holds_still_and_draws_nothing() {
    let mut rt = window(host(Kind::Week));
    let review = id(OWN, "Design review");
    let wednesday = date(2026, 12, 9);
    let at_review = grab(&rt, &review, wednesday);
    let by = [0.0, rt.state.choices.hour_height.points()];
    carry(&mut rt, at_review, by);
    assert!(!shown(&rt, &format!("lifted-{wednesday}")), "an invitation: Ploy decides when it is");
    let_go(&mut rt, at_review, by);
    assert_eq!(time_of(&rt, &review), utc("2026-12-09T14:00:00Z", "2026-12-09T15:00:00Z"));
    assert!(!rt.state.half.editor.is_open(), "no new event drawn through it");
}

#[test]
fn nothing_is_dragged_while_the_editor_is_open() {
    let mut rt = window(host(Kind::Week));
    actions::new_event(&mut rt.state);
    settle(&mut rt);
    let standup = id(OWN, "Standup");
    let at_standup = grab(&rt, &standup, date(2026, 12, 8));
    let by = [0.0, rt.state.choices.hour_height.points()];
    carry(&mut rt, at_standup, by);
    let_go(&mut rt, at_standup, by);
    assert_eq!(time_of(&rt, &standup), utc("2026-12-08T09:00:00Z", "2026-12-08T09:15:00Z"));

    // Pressed, an event shows its details, and the page around them closes them.
    click(&mut rt, &when::event_key_on(&standup, date(2026, 12, 8)));
    assert_eq!(rt.state.half.browsing().details(), Some(&standup));
    let (x, y) = hours_at(&rt, date(2026, 12, 12), 11 * 60);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.half.browsing().details(), None);
    assert!(rt.state.half.editor.is_beside() && !rt.state.half.is_asking(), "the editor as it was");
}
