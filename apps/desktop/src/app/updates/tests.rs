use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use ore_core::document::Href;
use ore_feature_settings::{Newer, Page};
use rune::Runtime;

use super::{Software, VERSION, next_minor};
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

/// The demo in a window, kept current through `feed`.
fn updating(feed: Arc<Feed>) -> (Runtime<App>, mpsc::Receiver<()>) {
    let mut app = demo();
    app.offer_updates(feed);
    window(app)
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

#[test]
fn ore_first_looks_a_while_after_its_window_opens_and_downloads_a_newer_ore_unasked() {
    let feed = offering(None);
    let (mut rt, woken) = updating(feed.clone());
    settle(&mut rt, &woken);
    assert_eq!(count(&feed.looks), 0, "never in the way of the first frames");

    rt.frame(11.0);
    settle(&mut rt, &woken);
    assert_eq!((count(&feed.looks), count(&feed.stages), count(&feed.installs)), (1, 1, 0));
    assert_eq!(words(&mut rt, &woken).as_deref(), Some("Ore 9.0.0 is ready. It goes in when you quit Ore, or now."));

    rt.frame(60.0);
    settle(&mut rt, &woken);
    assert_eq!(count(&feed.looks), 1, "the next look waits hours");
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
