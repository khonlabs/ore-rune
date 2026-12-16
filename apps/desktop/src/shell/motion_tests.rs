//! How the window moves, as a person sees it: what they do most in it is played on a virtual clock
//! and every frame checked for what snaps, blinks, jumps or never comes to rest
//! ([`motion_gate`]).

use std::sync::mpsc::Receiver;
use std::time::Duration;

use ore_core::fixture;
use ore_feature_workspace::{PaneId, Shows};
use rune::motion_gate::{self, AllowRow, Job, Recording, Run};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use crate::app::App;
use crate::testing::{scene, settle, shift_command, window};

/// What the checker finds that is meant, and why.
const ALLOW: &[AllowRow] = &[
    // What changes at once, so that nothing lies over what comes in its place.
    AllowRow::new("text-swap", "", "", "what is named anew reads so at once, as a browser's tab does"),
    AllowRow::new("pop-in", "panes/", "new-tab|t-1", "turning to a tab shows it at once"),
    AllowRow::new("pop-out", "panes/", "new-tab|t-1", "turning to a tab shows it at once"),
    AllowRow::new("pop-out", "-list", "space-1|t-1", "one account's mailboxes take the place of everyone's at once"),
    AllowRow::new("pop-out", "pane-3-body/home", "message-4", "a message takes home's place at once"),
    AllowRow::new("pop-out", "reader/reader-4", "message-4", "a message takes the last one's place at once"),
    AllowRow::new("pop-out", "home-quick", "home: type", "what is typed takes the place of what there is to begin"),
    AllowRow::new("jump", "home-suggestion", "home: type", "every letter is answered at once"),
    // What crosses for a moment as it moves.
    AllowRow::new("ink-overlap", "", "scope-flagged|space-", "another mailbox crossfades in"),
    AllowRow::new("remount", "message-rows/", "scope-flagged|space-", "another mailbox crossfades in"),
    AllowRow::new(
        "ink-overlap",
        "section-title",
        "t-1|message-4",
        "Recents comes in as the sections under it make way",
    ),
    AllowRow::new("ink-overlap", "label", "t-1|message-4", "a conversation comes in as those under it make way"),
    AllowRow::new("ink-overlap", "section-title", "open an account", "the next account passes them as they fade in"),
    AllowRow::new("ink-overlap", "", "add-note", "the menu fades out over the pane it added"),
    AllowRow::new("ink-overlap", "title/label", "new-tab", "the kit fades a tab's name between its two inks"),
    AllowRow::new("ink-overlap", "-header/", "close Chat", "messages' addresses and dates trade lines").max(2),
    AllowRow::new("jerk", "-slot", "close|minimize|carry", "a pane goes far on the spring all in the window moves on"),
    AllowRow::new(
        "appear-then-jump",
        "panes/",
        "side-by-side: new-tab",
        "the sidebar comes back beside a tab with room for it",
    ),
    // What nobody sees.
    AllowRow::new("", "sidebar-peek-edge", "", "the edge that calls the sidebar up draws nothing"),
    AllowRow::new("never-settles", "status/close", "new-tab", "a close button that is not shown").max(1),
    AllowRow::new("overshoot", "reader-files", "message-4", "its body comes a frame later, as it fades in").max(1),
    AllowRow::new("pixel-jitter", "", "message-4", "what is read goes from medium to regular, and its count changes"),
];

/// Frames a second the window is played at.
const HZ: f64 = 120.0;
/// Long enough for anything in the window to come to rest, in seconds.
const REST: f64 = 1.0;

/// A window played on the virtual clock. What it asks other threads for (a message's body, what a
/// search finds) is all there by the frame after, as on a computer with nothing else to do: waiting
/// for it takes none of the clock's time, so the same is found however busy the one the tests run
/// on is.
struct Played {
    run: Run<App>,
    woken: Receiver<()>,
}

impl Played {
    /// The scene `name`, at rest, its first frame recorded.
    fn at(name: &str) -> Self {
        let (mut rt, woken) = window(scene(name));
        settle(&mut rt, &woken);
        let mut run = Run::new(rt, HZ);
        run.idle(REST);
        run.step();
        Self { run, woken }
    }

    /// Does `f`, named `what`, and records the frame it lands on.
    fn act(&mut self, what: &str, f: impl FnOnce(&mut Runtime<App>)) {
        self.run.act(what, f);
        self.take_in();
    }

    /// Records `secs` of frames.
    fn play(&mut self, secs: f64) {
        for _ in 0..(secs * HZ).round() as usize {
            self.run.step();
            self.take_in();
        }
    }

    /// Has the window take in all it asked for, no time passing for it. A wake may be of something
    /// taken in already, so what says that all has come is the window itself.
    ///
    /// The frame the last of it lands on goes unrecorded, so what shows only then is found here: the
    /// frame after it, at the same moment, shows the same.
    fn take_in(&mut self) {
        if self.run.rt.state.is_settled() {
            return;
        }
        while !self.run.rt.state.is_settled() {
            self.woken.recv_timeout(Duration::from_secs(10)).expect("finished work wakes the window");
            self.run.rt.frame(0.0);
        }
        let landed = looks(&self.run.rt);
        self.run.rt.frame(0.0);
        let after = looks(&self.run.rt);
        let only_then = |one: &[Look], other: &[Look]| one.iter().find(|look| !other.contains(look)).cloned();
        if let Some(Look { path, .. }) = only_then(&landed, &after).or_else(|| only_then(&after, &landed)) {
            self.run.assert_invariant(path, false, "is otherwise for the one frame an answer lands on");
        }
    }
}

/// How an element is drawn, as far as a frame can get it wrong.
#[derive(Clone, PartialEq)]
struct Look {
    path: String,
    rect: [f32; 4],
    visible: [f32; 4],
    opacity: f32,
    label: Option<String>,
}

/// Every element of the window, as it is drawn now.
fn looks(rt: &Runtime<App>) -> Vec<Look> {
    let look = |e: ElementInfo| Look {
        path: e.path,
        rect: e.rect,
        visible: e.visible,
        opacity: e.opacity,
        label: e.label.or(e.text),
    };
    rt.elements().into_iter().map(look).collect()
}

/// Presses `key` as a hand does: the pointer comes to it, rests, then presses and lets go.
fn tap(played: &mut Played, key: &str) {
    let (x, y) = played.run.rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    played.act(&format!("point at {key}"), |rt| rt.pointer_move(x, y));
    played.play(0.2);
    played.act(&format!("press {key}"), |rt| rt.pointer_down(x, y));
    played.play(0.08);
    played.act(&format!("let go of {key}"), |rt| rt.pointer_up(x, y));
    played.play(REST);
}

fn played(name: &'static str, keys: &'static [&'static str]) -> (String, Job) {
    let job = move || {
        let mut played = Played::at(name);
        for key in keys {
            tap(&mut played, key);
        }
        played.run.rec
    };
    (format!("{name}: {}", keys.join(", ")), Box::new(job))
}

/// The pane of `shows` in the tab that shows.
fn pane(rt: &Runtime<App>, shows: Shows) -> PaneId {
    rt.state.workspace.tab().pane_showing(shows).expect("a pane shows it")
}

/// The pane of `shows` pressed on its `part`.
fn on_pane(name: &'static str, shows: Shows, part: &'static str, then: &'static str) -> (String, Job) {
    let job = move || {
        let mut played = Played::at(name);
        let id = pane(&played.run.rt, shows);
        tap(&mut played, &id.key(part));
        if !then.is_empty() {
            tap(&mut played, &id.key(then));
        }
        played.run.rec
    };
    (format!("{name}: {part} {shows:?} {then}"), Box::new(job))
}

/// The conversation open read down until its subject is out of sight, then back to its top.
fn read_down() -> Recording {
    let mut played = Played::at("reading");
    let (x, y) = played.run.rt.find("reader").expect("no reader");
    played.act("point at the reader", |rt| rt.pointer_move(x, y));
    for by in [-300.0, 600.0] {
        played.act("scroll", |rt| rt.wheel(x, y, by));
        played.play(REST);
    }
    played.run.rec
}

/// The personal account's mailboxes opened by its name, then closed again.
fn account_opened() -> Recording {
    let mut played = Played::at("home-recents");
    let name = played.run.rt.state.store.account(fixture::PERSONAL).expect("the demo's").title().to_owned();
    for _ in 0..2 {
        let named = |e: &ElementInfo| e.key.as_deref() == Some("section-header") && e.label.as_deref() == Some(&*name);
        let header = played.run.rt.elements().into_iter().find(named);
        let [x, y, w, h] = header.expect("no header").rect;
        played.act("press the account", |rt| {
            rt.pointer_move(x + w / 2.0, y + h / 2.0);
            rt.pointer_down(x + w / 2.0, y + h / 2.0);
            rt.pointer_up(x + w / 2.0, y + h / 2.0);
        });
        played.play(REST);
    }
    played.run.rec
}

fn typed() -> Recording {
    let mut played = Played::at("home");
    for letter in ["d", "e", "s", "i", "g", "n"] {
        played.act("type", |rt| rt.key(KeyEvent { key: Key::Text(letter.to_owned()), mods: Mods::default() }));
        played.play(0.12);
    }
    played.play(REST);
    played.run.rec
}

/// The pointer comes to `key`, presses it and lets go elsewhere, so that nothing comes of it.
fn touched(name: &'static str, key: &'static str) -> (String, Job) {
    let job = move || {
        let mut played = Played::at(name);
        let (x, y) = played.run.rt.find(key).unwrap_or_else(|| panic!("no {key}"));
        played.act("hover", |rt| rt.pointer_move(x, y));
        played.play(0.4);
        played.act("down", |rt| rt.pointer_down(x, y));
        played.play(0.4);
        played.act("away", |rt| {
            rt.pointer_move(1.0, 1.0);
            rt.pointer_up(1.0, 1.0);
        });
        played.play(REST);
        played.run.rec
    };
    (format!("{name}: touch {key}"), Box::new(job))
}

/// The list carried by its grip past the page beside it.
fn carried() -> Recording {
    let mut played = Played::at("browsing");
    let grip = pane(&played.run.rt, Shows::List).key("grip");
    let (x, y) = played.run.rt.find(&grip).expect("two panes have grips");
    played.act("take the grip", |rt| {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
    });
    for step in 1..=40_u8 {
        played.act("carry", |rt| rt.pointer_move(x + 14.0 * f32::from(step), y));
    }
    played.act("let go", |rt| rt.pointer_up(x + 560.0, y));
    played.play(REST);
    played.run.rec
}

fn sidebar_put_away_and_back() -> Recording {
    let mut played = Played::at("browsing");
    for _ in 0..2 {
        played.act("⇧⌘B", |rt| rt.key(KeyEvent { key: Key::Text("B".to_owned()), mods: shift_command() }));
        played.play(REST);
    }
    played.run.rec
}

#[test]
fn what_the_person_does_in_the_window_moves_as_one_glide() {
    let cells: Vec<(String, Job)> = vec![
        played("browsing", &["add", "add-note"]),
        played("browsing", &["new-tab"]),
        played("home", &["home-note"]),
        played("home", &["home-chat"]),
        played("home", &["home-compose"]),
        played("home", &["home-autopilot"]),
        played("home", &["t-1"]),
        played("side-by-side", &["new-tab", "t-1"]),
        played("browsing", &["message-4", "message-5"]),
        played("browsing", &["scope-flagged"]),
        on_pane("browsing", Shows::Page, "close", ""),
        on_pane("browsing", Shows::List, "minimize", "pill"),
        on_pane("side-by-side", Shows::Chat, "close", ""),
        touched("home", "home-note"),
        touched("home", "add"),
        ("home: type".into(), Box::new(typed)),
        ("browsing: carry the list".into(), Box::new(carried)),
        ("browsing: sidebar".into(), Box::new(sidebar_put_away_and_back)),
        ("reading: read down".into(), Box::new(read_down)),
        ("home-recents: open an account".into(), Box::new(account_opened)),
        played("home-recents", &["space-1", "space-all"]),
    ];
    motion_gate::gate_rows(cells, ALLOW);
}
