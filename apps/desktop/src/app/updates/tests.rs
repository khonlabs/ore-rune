use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use ore_core::document::Href;
use ore_feature_settings::{Newer, Page};
use ore_ui::format;
use rune::Runtime;

use super::{FIRST_LOOK, FRESH, INTERVAL, Schedule, Software, VERSION, next_minor};
use crate::App;
use crate::app::Half;
use crate::testing::{click_in_sidebar, demo, marked, settle, told, window};

/// A release feed offering `newer`, counting what is asked of it.
#[derive(Default)]
struct Feed {
    newer: Option<Newer>,
    looks: AtomicUsize,
    stages: AtomicUsize,
    installs: AtomicUsize,
    /// How long putting it in place takes.
    install_takes: Duration,
    /// How many installs have finished.
    installed: AtomicUsize,
    /// Why putting it in place fails, when it does.
    refusal: Option<&'static str>,
}

impl Software for Feed {
    fn latest(&self) -> Result<Option<Newer>, String> {
        self.looks.fetch_add(1, Ordering::SeqCst);
        Ok(self.newer.clone())
    }

    fn stage(&self, _: &str) -> Result<(), String> {
        self.stages.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn install(&self) -> Result<(), String> {
        self.installs.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(self.install_takes);
        self.installed.fetch_add(1, Ordering::SeqCst);
        self.refusal.map_or(Ok(()), |why| Err(why.to_owned()))
    }
}

fn offering(held: Option<&str>) -> Arc<Feed> {
    let page = Href::parse("https://updates.example/ore/Ore.dmg").unwrap();
    let newer = Newer { version: "9.0.0".to_owned(), page, held: held.map(str::to_owned) };
    Arc::new(Feed { newer: Some(newer), ..Feed::default() })
}

fn count(counter: &AtomicUsize) -> usize {
    counter.load(Ordering::SeqCst)
}

/// The demo in a window, kept current through `feed`, as if Ore had just looked: nothing it does
/// unasked comes due while a test runs, however slowly.
fn updating(feed: Arc<Feed>) -> (Runtime<App>, mpsc::Receiver<()>) {
    let mut app = demo();
    app.offer_updates(feed);
    let (mut rt, woken) = window(app);
    looked_ago(&mut rt, SignedDuration::ZERO);
    (rt, woken)
}

/// Sets Ore's last look `ago` on the wall clock, whatever the window's clock says: as when the
/// computer has slept since.
fn looked_ago(rt: &mut Runtime<App>, ago: SignedDuration) {
    let at = format::now() - ago;
    rt.update(move |app, _| app.updating.as_mut().expect("kept current").schedule.restart(at));
}

/// What the row in Settings › General says.
fn words(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>) -> Option<String> {
    if rt.state.settings.page() != Some(Page::General) {
        rt.update(|app, _| app.settings.open());
        settle(rt, woken);
    }
    let detail = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("settings-updates-detail"));
    detail.and_then(|e| e.text)
}

/// A moment on the wall clock, `minutes` after an hour of no consequence.
fn at(minutes: i64) -> Timestamp {
    Timestamp::from_second(1_800_000_000).unwrap() + SignedDuration::from_mins(minutes)
}

#[test]
fn ore_first_looks_a_while_after_its_window_first_polls_then_hourly() {
    let mut schedule = Schedule::default();
    assert_eq!(schedule.due(at(0), false), at(0) + FIRST_LOOK, "never in the way of the first frames");
    assert_eq!(schedule.due(at(0) + SignedDuration::from_secs(4), false), at(0) + FIRST_LOOK, "the wait runs on");

    schedule.restart(at(1));
    assert_eq!(schedule.due(at(1), false), at(1) + INTERVAL);
    assert_eq!(INTERVAL, SignedDuration::from_hours(1), "a release reaches a copy left open within the hour");
}

#[test]
fn the_row_in_front_of_the_person_looks_again_once_its_answer_is_minutes_old() {
    let mut schedule = Schedule::default();
    schedule.restart(at(0));
    assert_eq!(schedule.due(at(1), true), at(0) + FRESH);
    assert_eq!(schedule.due(at(1), false), at(0) + INTERVAL, "out of sight, the hour again");
}

#[test]
fn a_look_the_person_asks_for_puts_off_the_next_ore_makes_unasked() {
    let mut schedule = Schedule::default();
    schedule.restart(at(0));
    // Check Now, three quarters of an hour on.
    schedule.restart(at(45));
    assert_eq!(schedule.due(at(50), false), at(45) + INTERVAL);
}

#[test]
fn a_clock_set_back_waits_from_where_it_reads_now() {
    let mut schedule = Schedule::default();
    schedule.restart(at(24 * 60));
    assert_eq!(schedule.due(at(0), false), at(0) + INTERVAL, "not a day and an hour");
}

#[test]
fn ore_looks_unasked_once_its_hour_has_passed_on_the_wall_clock_and_downloads_a_newer_ore() {
    let feed = offering(None);
    let (mut rt, woken) = updating(feed.clone());
    settle(&mut rt, &woken);
    assert_eq!(count(&feed.looks), 0, "an hour to go");

    // The computer slept the night through: the window's clock stood still meanwhile.
    looked_ago(&mut rt, SignedDuration::from_hours(9));
    settle(&mut rt, &woken);
    assert_eq!((count(&feed.looks), count(&feed.stages), count(&feed.installs)), (1, 1, 0));
    assert_eq!(words(&mut rt, &woken).as_deref(), Some("Ore 9.0.0 is ready. It goes in when you quit Ore, or now."));

    settle(&mut rt, &woken);
    assert_eq!(count(&feed.looks), 1, "the next look waits from this one");
}

#[test]
fn opening_settings_on_an_answer_minutes_old_looks_again() {
    let feed = Arc::new(Feed::default());
    let (mut rt, woken) = updating(feed.clone());
    looked_ago(&mut rt, SignedDuration::from_mins(20));
    settle(&mut rt, &woken);
    assert_eq!(count(&feed.looks), 0, "out of sight, the hour isn’t up");

    assert_eq!(words(&mut rt, &woken).as_deref(), Some("Ore is up to date."));
    assert_eq!(count(&feed.looks), 1, "the person sees what the feed says now");

    rt.update(|app, _| app.settings.show(Page::Accounts));
    rt.update(|app, _| app.settings.show(Page::General));
    settle(&mut rt, &woken);
    assert_eq!(count(&feed.looks), 1, "an answer just had stands");
}

#[test]
fn a_downloaded_update_goes_in_as_ore_quits() {
    let feed = offering(None);
    let (mut rt, woken) = updating(feed.clone());
    rt.update(|app, _| app.check_for_updates());
    settle(&mut rt, &woken);
    assert_eq!(count(&feed.stages), 1);

    rt.update(|app, tx| app.close(tx));
    assert_eq!(count(&feed.installs), 1, "in place before Ore has gone");
    rt.update(|app, tx| app.close(tx));
    assert_eq!(count(&feed.installs), 1, "once, whichever of quit and close comes first");
}

#[test]
fn restart_to_update_puts_it_in_place_at_once() {
    let feed = offering(None);
    let (mut rt, woken) = updating(feed.clone());
    rt.update(|app, _| app.check_for_updates());
    settle(&mut rt, &woken);

    rt.update(|app, _| app.restart_to_update());
    settle(&mut rt, &woken);
    assert_eq!(count(&feed.installs), 1);
    assert_eq!(words(&mut rt, &woken).as_deref(), Some("Installing Ore 9.0.0…"), "until Ore has gone");
}

#[test]
fn quitting_while_restart_to_update_puts_it_in_place_waits_for_it() {
    let slow = Feed { install_takes: Duration::from_millis(300), ..Arc::into_inner(offering(None)).unwrap() };
    let feed = Arc::new(slow);
    let (mut rt, woken) = updating(feed.clone());
    rt.update(|app, _| app.check_for_updates());
    settle(&mut rt, &woken);

    rt.update(|app, _| app.restart_to_update());
    // Quit before it is in place.
    rt.update(|app, tx| app.close(tx));
    assert_eq!(count(&feed.installed), 1, "in place before Ore has gone, not cut off halfway");
    assert_eq!(count(&feed.installs), 1, "put in once");
}

#[test]
fn a_copy_that_cant_replace_itself_downloads_nothing_and_links_to_the_newer_ore() {
    let why = "this copy of Ore can’t replace itself: move it to Applications";
    let feed = offering(Some(why));
    let (mut rt, woken) = updating(feed.clone());
    rt.update(|app, _| app.check_for_updates());
    settle(&mut rt, &woken);
    assert_eq!(count(&feed.stages), 0);
    assert_eq!(words(&mut rt, &woken), Some(format!("Ore 9.0.0 is out, but {why}.")));

    rt.update(|app, tx| app.close(tx));
    assert_eq!(count(&feed.installs), 0);
}

#[test]
fn the_latest_ore_is_said_to_be_up_to_date() {
    let feed = Arc::new(Feed::default());
    let (mut rt, woken) = updating(feed.clone());
    rt.update(|app, _| app.check_for_updates());
    settle(&mut rt, &woken);
    assert_eq!(words(&mut rt, &woken).as_deref(), Some("Ore is up to date."));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(format!("Ore {VERSION}").as_str())));
}

#[test]
fn a_copy_that_doesnt_keep_itself_current_has_no_row() {
    let (mut rt, woken) = window(demo());
    rt.update(|app, _| app.settings.open());
    settle(&mut rt, &woken);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("settings-appearance")), "General shows");
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("settings-updates-detail")));
}

/// What the button at the foot of the sidebar is called, while it shows.
fn sidebar_button(rt: &Runtime<App>) -> Option<String> {
    let button = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("update-button"));
    button.map(|e| e.label.unwrap_or_default())
}

#[test]
fn a_newer_ore_downloaded_offers_restart_to_update_at_the_foot_of_either_sidebar() {
    let feed = offering(None);
    let (mut rt, woken) = updating(feed.clone());
    settle(&mut rt, &woken);
    assert_eq!(sidebar_button(&rt), None, "nothing known yet");
    assert!(!marked(&rt));

    rt.update(|app, _| app.check_for_updates());
    settle(&mut rt, &woken);
    assert!(marked(&rt), "the dock says something waits among the mailboxes");
    assert_eq!(sidebar_button(&rt).as_deref(), Some("Restart to Update"));
    rt.update(|app, _| app.show_half(Half::Calendar));
    settle(&mut rt, &woken);
    assert_eq!(sidebar_button(&rt).as_deref(), Some("Restart to Update"), "the calendar's sidebar too");

    click_in_sidebar(&mut rt, &woken, "update-button");
    assert_eq!(count(&feed.installs), 1);
    assert_eq!(sidebar_button(&rt).as_deref(), Some("Installing Update…"), "until Ore has gone");
}

#[test]
fn the_latest_ore_shows_nothing_at_the_foot_of_the_sidebar() {
    let feed = Arc::new(Feed::default());
    let (mut rt, woken) = updating(feed.clone());
    rt.update(|app, _| app.check_for_updates());
    settle(&mut rt, &woken);
    assert_eq!(count(&feed.looks), 1);
    assert_eq!(sidebar_button(&rt), None);
}

#[test]
fn a_restart_whose_update_wont_go_in_is_told_over_the_window() {
    let refusing = Feed { refusal: Some("the disk is full"), ..Arc::into_inner(offering(None)).unwrap() };
    let feed = Arc::new(refusing);
    let (mut rt, woken) = updating(feed.clone());
    rt.update(|app, _| app.check_for_updates());
    settle(&mut rt, &woken);

    click_in_sidebar(&mut rt, &woken, "update-button");
    assert_eq!(count(&feed.installed), 1);
    let problems: Vec<String> = told(&rt).into_iter().map(|(_, words)| words).collect();
    assert_eq!(problems, ["Couldn’t update Ore: the disk is full."]);
    assert_eq!(sidebar_button(&rt), None, "Ore stays as it was, and looks again in its time");
}

#[test]
fn an_update_that_wont_go_in_as_ore_quits_tells_no_one() {
    let refusing = Feed { refusal: Some("the disk is full"), ..Arc::into_inner(offering(None)).unwrap() };
    let feed = Arc::new(refusing);
    let (mut rt, woken) = updating(feed.clone());
    rt.update(|app, _| app.check_for_updates());
    settle(&mut rt, &woken);

    rt.update(|app, tx| app.close(tx));
    assert_eq!(count(&feed.installed), 1);
    assert!(told(&rt).is_empty(), "Ore has gone");
}

#[test]
fn a_copy_that_cant_replace_itself_offers_its_download_at_the_foot_of_the_sidebar() {
    let feed = offering(Some("this copy of Ore can’t replace itself: move it to Applications"));
    let (mut rt, woken) = updating(feed);
    rt.update(|app, _| app.check_for_updates());
    settle(&mut rt, &woken);
    assert_eq!(sidebar_button(&rt).as_deref(), Some("Download Update"));
}

#[test]
fn a_copy_that_doesnt_keep_itself_current_has_no_sidebar_button() {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);
    assert!(rt.find("settings-button").is_some());
    assert_eq!(sidebar_button(&rt), None);
}

#[test]
fn the_demos_newer_ore_is_the_next_minor_version() {
    assert_eq!(next_minor("0.1.3"), "0.2.0");
    assert_eq!(next_minor("1.9.0"), "1.10.0");
}
