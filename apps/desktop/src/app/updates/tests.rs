use std::sync::{Arc, mpsc};
use std::time::Duration;

use ore_feature_settings::{Last, UpdatesOffer, UpdatesPhase as Phase};
use ore_update::{
    Copy, Platform, Progress, QuitDecision, QuitRequester, Report, Snapshot, StageStep, Target, UpdaterService, View,
    Waker,
};

use super::{Demo, VERSION, next_minor, phase};
use crate::testing::{demo, settle, told, window};

fn snapshot(state: View, progress: Option<Progress>) -> Snapshot {
    Snapshot {
        state,
        progress,
        staging: None,
        version: VERSION.to_owned(),
        channel: "stable".to_owned(),
        quiet_until: None,
    }
}

#[test]
fn the_row_draws_where_the_updater_stands() {
    let last = Last::Unknown;
    let at = |state| phase(&snapshot(state, None), &last);
    assert_eq!(at(View::Starting), None, "the row waits for the updater to know the copy");
    assert_eq!(at(View::Disabled), None, "a copy that can't keep itself current has none");
    assert_eq!(at(View::Idle), Some(Phase::Idle(Last::Unknown)));
    assert_eq!(at(View::UpToDate), Some(Phase::Idle(Last::Latest)));
    assert_eq!(at(View::Checking), Some(Phase::Checking));
    assert_eq!(at(View::Ready("0.9.0".into())), Some(Phase::Ready("0.9.0".into())));
    assert_eq!(at(View::Installing("0.9.0".into())), Some(Phase::Installing("0.9.0".into())));
    assert_eq!(at(View::Installed("0.9.0".into())), Some(Phase::Installed("0.9.0".into())));
    assert_eq!(at(View::DownloadRequired("0.9.0".into())), Some(Phase::Download("0.9.0".into())));
}

#[test]
fn a_download_shows_how_far_it_has_come_once_its_size_is_known() {
    let downloading = View::Downloading("0.9.0".into());
    // The whole of a newer Ore, or a patch in place of it, each by its own size.
    for step in [StageStep::Downloading { delta: false }, StageStep::Downloading { delta: true }] {
        let half = Progress { step, downloaded: 50, total: 100 };
        assert_eq!(
            phase(&snapshot(downloading.clone(), Some(half)), &Last::Unknown),
            Some(Phase::Downloading { version: "0.9.0".into(), done: Some(0.5) })
        );
    }
    let unknown = Progress { step: StageStep::Downloading { delta: false }, downloaded: 50, total: 0 };
    assert_eq!(
        phase(&snapshot(downloading, Some(unknown)), &Last::Unknown),
        Some(Phase::Downloading { version: "0.9.0".into(), done: None })
    );
}

#[test]
fn a_look_nobody_asked_for_that_failed_leaves_what_the_person_last_heard() {
    let failed = snapshot(View::Error("offline".into()), None);
    assert_eq!(phase(&failed, &Last::Latest), Some(Phase::Idle(Last::Latest)));
    let asked = Last::Failed("the feed answered 503".into());
    assert_eq!(phase(&failed, &asked), Some(Phase::Idle(asked.clone())));
}

#[test]
fn the_demo_offers_the_next_minor_version() {
    assert_eq!(next_minor("0.1.3"), "0.2.0");
    assert_eq!(next_minor("1.9.0"), "1.10.0");
}

#[test]
fn a_look_the_person_asks_for_downloads_the_newer_ore_and_offers_restart() {
    let mut app = demo();
    app.offer_updates(Demo::start);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert_eq!(rt.state.updates_offer(), Some(UpdatesOffer::Check), "nothing looked for yet");

    rt.update(|app, _| app.check_for_updates());
    settle(&mut rt, &woken);
    let newer = next_minor(VERSION);
    assert_eq!(rt.state.updates_offer(), Some(UpdatesOffer::Restart(&newer)));

    rt.update(|app, _| app.install_update());
    settle(&mut rt, &woken);
    assert_eq!(rt.state.updates_offer(), Some(UpdatesOffer::Installing(&newer)), "Ore quits into it");
    assert!(told(&rt).is_empty());
}

/// A newer Ore that downloads but won't go in, saying why.
struct Refused;

impl Platform for Refused {
    fn version(&self) -> &str {
        VERSION
    }

    fn check(&self) -> Result<Option<Target>, String> {
        Ok(Some(Target::Restart("9.0.0".to_owned())))
    }

    fn stage(&self, _: Report<'_>) -> Result<(), String> {
        Ok(())
    }

    fn install(&self) -> Result<(), String> {
        Err("the Applications folder is read-only".to_owned())
    }
}

fn refusing(waker: Waker) -> UpdaterService {
    asking_to_quit(Arc::new(|_, reply| reply(QuitDecision::Approved)), waker)
}

/// An updater whose update won't go in, asking Ore to quit for it through `quit`.
fn asking_to_quit(quit: QuitRequester, waker: Waker) -> UpdaterService {
    let copy = Copy { version: VERSION.to_owned(), updates: std::env::temp_dir().join("ore-test-updates") };
    ore_update::start_with(&copy, Box::new(|| Some(Arc::new(Refused) as Arc<dyn Platform>)), quit, waker)
}

#[test]
fn an_update_that_wont_go_in_on_restart_tells_the_person_why_and_ore_stays() {
    let mut app = demo();
    app.offer_updates(refusing);
    let (mut rt, woken) = window(app);
    rt.update(|app, _| app.check_for_updates());
    settle(&mut rt, &woken);
    assert_eq!(rt.state.updates_offer(), Some(UpdatesOffer::Restart("9.0.0")));

    rt.update(|app, _| app.install_update());
    settle(&mut rt, &woken);
    let told: Vec<String> = told(&rt).into_iter().map(|(_, words)| words).collect();
    assert!(
        told.iter().any(|words| words.contains("the Applications folder is read-only")),
        "the person hears why: {told:?}"
    );
}

#[test]
fn a_person_who_has_ore_stay_isnt_told_that_the_update_didnt_go_in() {
    let (asked, answers) = mpsc::channel();
    let quit: QuitRequester = Arc::new(move |_, reply| asked.send(reply).unwrap());
    let mut app = demo();
    app.offer_updates(|waker| asking_to_quit(quit, waker));
    let (mut rt, woken) = window(app);
    rt.update(|app, _| app.check_for_updates());
    settle(&mut rt, &woken);
    rt.update(|app, _| app.install_update());
    let reply = answers.recv_timeout(Duration::from_secs(10)).expect("the updater asks Ore to quit");

    rt.update(|app, tx| app.stay(tx));
    reply(QuitDecision::Cancelled);
    settle(&mut rt, &woken);
    assert_eq!(told(&rt), [], "they know");
    assert_eq!(rt.state.updates_offer(), Some(UpdatesOffer::Restart("9.0.0")), "still there to take");
}
