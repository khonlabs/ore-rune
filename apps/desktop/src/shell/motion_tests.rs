//! How the window moves, as a person sees it: what they do most in it is played on a virtual clock
//! and every frame checked for what snaps, blinks, jumps or never comes to rest
//! ([`motion_gate`]).

use std::sync::mpsc::Receiver;
use std::time::Duration;

use ore_feature_workspace::{PaneId, Shows};
use rune::motion_gate::{self, AllowRow, Job, Recording, Run};
use rune::{ElementInfo, Key, KeyEvent, Runtime, WheelEvent};

use crate::app::App;
use crate::testing::{arriving, command, inbox_server, scene, served, settle, shift_command, window, window_sized};

/// What the checker finds that is meant, and why.
const ALLOW: &[AllowRow] = &[
    // What changes at once, so that nothing lies over what comes in its place.
    AllowRow::new("text-swap", "", "", "what is named anew reads so at once, as a browser's tab does"),
    AllowRow::new("pop-in", "panes/", "new-tab|t-1", "turning to a tab shows it at once"),
    AllowRow::new("pop-out", "panes/", "new-tab|t-1", "turning to a tab shows it at once"),
    AllowRow::new("pop-out", "reader/reader-4", "message-4", "a message takes the last one's place at once"),
    AllowRow::new(
        "pop-out",
        "get-mail/",
        "newer mail",
        "mail got before its loader shows takes the glyph back at once",
    ),
    AllowRow::new(
        "pop-out",
        "-written-answer-",
        "composer-1-answer-forward",
        "an answer switched to another way takes the last way's place at once, as a message the reader steps to does",
    ),
    AllowRow::new(
        "ink-overlap",
        "content/label",
        "composer-1-answer-forward",
        "the menu of ways to answer fades as it closes, floating over the forward that comes up under it",
    ),
    AllowRow::new(
        "pop-out",
        "-keys/",
        "settings-shortcuts",
        "the field for a shortcut's new keys and the keys it has take each other's place at once",
    ),
    // A tab made anew comes to rest under the pointer that asked for it, and then shows that it is
    // there, as any tab does: a name drawn shorter, and the close button beside it.
    AllowRow::new("never-settles", "/close", "browsing: new-tab", "the tab under the pointer can be closed").max(1),
    AllowRow::new("never-settles", "status/ground-", "browsing: new-tab", "what lies under the close button").max(2),
    AllowRow::new("never-settles", "rest/label", "browsing: new-tab", "the name as long as the tab").max(1),
    AllowRow::new("never-settles", "title/hovered", "browsing: new-tab", "the name beside the close button").max(1),
    // The page's month or year, as another is scrolled to: named anew, at once.
    AllowRow::new("pop-in", "mini-month/", "scroll on", "the sidebar's month is the one scrolled to at once"),
    AllowRow::new("pop-out", "mini-month/", "scroll on", "the sidebar's month is the one scrolled to at once"),
    AllowRow::new("jump", "mini-month/", "scroll on", "the name of the sidebar's month is as long as it reads").max(1),
    AllowRow::new("jump", "calendar-", "scroll on", "what stands after the page's title goes with its length").max(4),
    // What crosses for a moment as it moves.
    AllowRow::new("ink-overlap", "", "scope-flagged", "another mailbox crossfades in"),
    AllowRow::new("remount", "message-rows/", "scope-flagged", "another mailbox crossfades in"),
    AllowRow::new("ink-overlap", "", "add-calendar", "the calendar's sidebar crossfades in for the mail's"),
    AllowRow::new(
        "ink-overlap",
        "mini-month/",
        "scroll on",
        "the sidebar's month crossfades to the one the page is taken to",
    ),
    AllowRow::new("ink-overlap", "title/label", "new-tab", "the kit fades a tab's name between its two inks"),
    AllowRow::new(
        "ink-overlap",
        "message-",
        "turn tabs off|panes joined",
        "the mail shows through Settings as it fades",
    ),
    AllowRow::new("ink-overlap", "reader-body-", "panes joined", "a message shows through Settings as it fades"),
    AllowRow::new(
        "ink-overlap",
        "reader-body-",
        "composer-1-pop-out",
        "the conversation shows through the answer popped out as it fades in over it, in the corner",
    ),
    AllowRow::new(
        "ink-overlap",
        "reader-",
        "reader-reply",
        "the page passes under the bar that starts an answer, which floats on glass and fades as the answer comes",
    )
    // Eight in each of the three cells, or ten where the worker has what the answer starts from
    // within the very frame that asks for it: the page then glides a few points further on.
    .max(30),
    AllowRow::new(
        "ink-overlap",
        "message-",
        "newer mail",
        "the rows pass under the new mail's button, which floats on glass over them",
    )
    .max(8),
    AllowRow::new(
        "jerk",
        "-slot",
        "close|minimize|carry|add-calendar|browsing: message-4",
        "a pane goes far on the spring all in the window moves on",
    ),
    AllowRow::new(
        "jerk",
        "message-",
        "browsing: add-pane, add-calendar",
        "what stands at the end of the list's rows goes with its edge, as far as the calendar comes in",
    )
    .max(19),
    AllowRow::new(
        "jerk",
        "calendar-editor",
        "calendar-schedule",
        "the editor goes as far as it is wide on the spring all in the window moves on",
    )
    .max(1),
    AllowRow::new(
        "appear-then-jump",
        "panes/",
        "side-by-side: new-tab",
        "the sidebar comes back beside a tab with room for it",
    ),
    // What nobody sees.
    AllowRow::new("", "sidebar-peek-edge", "", "the edge that calls the sidebar up draws nothing"),
    AllowRow::new(
        "never-settles",
        "",
        "side-by-side: new-tab",
        "the tabs follow the sidebar's edge through the last hundredths of a point of its spring",
    ),
    AllowRow::new(
        "never-settles",
        "reader/reader-3/#0",
        "reader-reply",
        "the page goes far to the answer, through the last hundredths of a point of its spring",
    )
    .max(1),
    AllowRow::new(
        "never-settles",
        "",
        "scroll on",
        "the rows go a page on, through the last tenths of a point of the spring any page scrolls on",
    )
    .max(2),
    AllowRow::new("never-settles", "days/now", "add-calendar", "the line of now goes down a minute as one turns")
        .max(2),
    AllowRow::new(
        "appear-then-jump",
        "status/ground-rest",
        "side-by-side: new-tab",
        "a slot's ground in its tab's own colour, as the tabs follow the sidebar's edge",
    )
    .max(1),
    AllowRow::new(
        "appear-then-jump",
        "panes-divider-0",
        "browsing: add-pane, add-calendar",
        "the gap between two panes draws nothing until the pointer is on it",
    )
    .max(1),
    AllowRow::new(
        "appear-then-jump",
        "reader-",
        "browsing: message-4",
        "its body comes a frame later, with no more than the page's edge in the window yet",
    )
    .max(4),
    AllowRow::new("overshoot", "reader-files", "message-4", "its body comes a frame later, as it fades in").max(1),
    // rune-kit's segmented control sets the label picked anew a pixel over as it is chosen, the Theme
    // picker beside it alike.
    AllowRow::new("pixel-jitter", "segment", "panes joined", "the label picked is set anew as it is chosen").max(2),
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
        let (rt, woken) = window(scene(name));
        Self::from(rt, woken)
    }

    /// The window `rt`, woken through `woken`, at rest, its first frame recorded.
    fn from(mut rt: Runtime<App>, woken: Receiver<()>) -> Self {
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

/// The editor open on a new event beside the calendar's page, and let go again.
fn event_beside_the_page() -> Recording {
    let mut played = Played::at("calendar-schedule");
    played.act("new event", |rt| rt.key(KeyEvent { key: Key::Command('n'), mods: command() }));
    played.play(REST);
    tap(&mut played, "calendar-editor-cancel");
    played.run.rec
}

/// The scene `name`'s calendar page, whose rows go on in `rows`, scrolled down by a mouse wheel turned
/// thrice and up by one turn, then taken back and forth by its buttons.
fn scrolled_on(name: &'static str, rows: &'static str) -> (String, Job) {
    let job = move || {
        let mut played = Played::at(name);
        let (x, y) = played.run.rt.find(rows).expect("the page's rows show");
        played.act("point at the page", |rt| rt.pointer_move(x, y));
        played.play(0.2);
        for (ticks, rest) in [(-1.0, 0.1), (-1.0, 0.1), (-1.0, REST), (1.0, REST)] {
            played.act("turn the wheel", |rt| {
                let mut notch = WheelEvent::new(0.0, 100.0 * ticks);
                (notch.x, notch.y, notch.notch, notch.ticks) = (x, y, true, Some(ticks));
                rt.wheel_event(notch);
            });
            played.play(rest);
        }
        for key in ["calendar-next", "calendar-previous"] {
            tap(&mut played, key);
        }
        played.run.rec
    };
    (format!("{name}: scroll on"), Box::new(job))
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
    let mut played = Played::at("reading");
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

/// The tabs turned off as their menu shows the person: right-clicked, Turn Off Tabs…, then the switch
/// in Settings, the strip going from behind it.
fn tabs_turned_off() -> Recording {
    let mut played = Played::at("new-tab");
    let (x, y) = played.run.rt.find("t-1").expect("no t-1");
    played.act("point at the tab", |rt| rt.pointer_move(x, y));
    played.play(0.2);
    played.act("right-click the tab", |rt| {
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
    });
    played.play(REST);
    tap(&mut played, "tabs-menu-turn-off");
    tap(&mut played, "settings-window-tabs");
    played.run.rec
}

/// Mail comes above the rows read further down All Inboxes: the button that floats up over the
/// list, and the list going up to the mail as the button is pressed.
fn newer_mail() -> Recording {
    let server = inbox_server();
    let (rt, woken) = window_sized(served(&server), (crate::SIZE.0, 560.0));
    let mut played = Played::from(rt, woken);
    let (x, y) = played.run.rt.find("message-scroll-all-inboxes").expect("All Inboxes shows");
    played.act("point at the list", |rt| rt.pointer_move(x, y));
    played.act("read down", |rt| rt.wheel(x, y, -2000.0));
    played.play(REST);
    server.put(arriving("m1"));
    played.act("get mail", |rt| rt.update(|app, _| assert!(app.get_mail())));
    played.play(REST);
    tap(&mut played, "message-newer");
    // From this far down, the glide's spring takes more than a second to its last tenth of a point.
    played.play(REST);
    played.run.rec
}

/// The panes joined from Settings, the mail glimpsed behind it, then Settings closed on them; and
/// set apart again.
fn panes_joined_and_apart() -> Recording {
    let mut played = Played::at("settings");
    for style in ["Joined", "Separate"] {
        let segment = |e: &ElementInfo| matches!(e.role, "radio" | "tab") && e.label.as_deref() == Some(style);
        let [x, y, w, h] = played.run.rt.elements().into_iter().find(segment).expect("Settings offers it").rect;
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        played.act(&format!("point at {style}"), |rt| rt.pointer_move(x, y));
        played.play(0.2);
        played.act(&format!("pick {style}"), |rt| {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        });
        played.play(REST);
    }
    played.act("close Settings", |rt| rt.key(KeyEvent { key: Key::Escape, mods: Default::default() }));
    played.play(REST);
    played.run.rec
}

/// The last tab closed on a message, by its key: the window stays, on every Inbox.
fn last_tab_closed() -> Recording {
    let mut played = Played::at("reading");
    played.act("⌘W", |rt| rt.key(KeyEvent { key: Key::Text("w".to_owned()), mods: command() }));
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

/// Files let go on a message being written, then one of them taken off, and given back.
fn files_attached() -> Recording {
    let folder = tempfile::tempdir().unwrap();
    let paths = ["Plan.pdf", "Budget.xlsx", "Notes.txt"].map(|name| folder.path().join(name));
    for path in &paths {
        std::fs::write(path, b"What it says.").unwrap();
    }
    let mut played = Played::at("compose");
    let at = played.run.rt.find("composer-1-body");
    played.act("let go of files", |rt| rt.drop_files(paths.to_vec(), at));
    played.play(REST);
    // The one left says itself what the line over them said, which goes, and comes back with the next.
    for _ in 0..2 {
        tap(&mut played, "composer-1-file-0-remove");
    }
    played.act("⌘Z", |rt| rt.key(KeyEvent { key: Key::Text("z".to_owned()), mods: command() }));
    played.play(REST);
    played.run.rec
}

/// Where the element whose path ends in `key` is drawn now.
fn drawn(played: &Played, key: &str) -> Option<[f32; 4]> {
    played.run.rt.elements().into_iter().find(|e| e.path.ends_with(key)).map(|e| e.rect)
}

#[test]
fn the_page_glides_to_an_answer_under_a_message_longer_than_the_window() {
    let mut played = Played::at("reading");
    let [_, top, _, height] = drawn(&played, "/reader").expect("no reader");
    let foot = top + height;
    let (x, y) = played.run.rt.find("reader-reply").expect("no Reply");
    played.act("press Reply", |rt| {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
    });
    let mut page = vec![drawn(&played, "reader-conversation").expect("no conversation")[1]];
    played.act("let go", |rt| rt.pointer_up(x, y));
    for _ in 0..(1.5 * HZ) as usize {
        page.push(drawn(&played, "reader-conversation").expect("no conversation")[1]);
        played.play(1.0 / HZ);
    }
    let [_, answer, _, tall] = drawn(&played, "composer-1-inline").expect("no answer");
    assert!(answer >= top && answer + tall <= foot, "all of it is in view: {answer} to {}", answer + tall);
    let steps: Vec<f32> = page.windows(2).map(|at| at[0] - at[1]).collect();
    let gone: f32 = steps.iter().sum();
    assert!(gone > 300.0, "the answer started out of sight: {gone}");
    assert!(steps.iter().all(|step| (-0.5..gone / 8.0).contains(step)), "in one glide, never at once: {steps:?}");
}

/// The message list's headings stick, for which Rune would lay every popover over every dialog.
#[test]
fn a_question_lies_over_the_list_it_was_asked_from() {
    let asked = Played::at("send-again").run.rec;
    let drawn = |key: &str| {
        let track = asked.tracks.iter().find(|track| track.path.ends_with(key)).unwrap_or_else(|| panic!("no {key}"));
        track.frames.last().expect("it shows").1.draw_order
    };
    assert!(drawn("/outbox-content") < drawn("/outbox-question-scrim"), "the list is dimmed with the window");
    assert!(drawn("/outbox-question-scrim") < drawn("/outbox-question-dialog"));
}

#[test]
fn what_the_person_does_in_the_window_moves_as_one_glide() {
    let cells: Vec<(String, Job)> = vec![
        played("browsing", &["new-tab"]),
        played("browsing", &["add-pane", "add-calendar"]),
        played("new-tab", &["t-1"]),
        played("side-by-side", &["new-tab", "t-1"]),
        played("browsing", &["message-4", "message-5"]),
        played("browsing", &["scope-flagged"]),
        on_pane("reading", Shows::Page, "close", ""),
        ("reading: close the last tab".into(), Box::new(last_tab_closed)),
        on_pane("reading", Shows::List, "minimize", "pill"),
        on_pane("assistant", Shows::Chat, "close", ""),
        on_pane("reading-joined", Shows::List, "minimize", "pill"),
        played("reading-joined", &["add-pane", "add-calendar"]),
        touched("browsing", "new-message"),
        touched("browsing", "add-pane"),
        ("reading: carry the list".into(), Box::new(carried)),
        ("browsing: sidebar".into(), Box::new(sidebar_put_away_and_back)),
        ("new-tab: turn tabs off".into(), Box::new(tabs_turned_off)),
        ("settings: panes joined and apart".into(), Box::new(panes_joined_and_apart)),
        played("settings-shortcuts", &["settings-shortcut-window.undo", "settings-shortcut-recorder-cancel"]),
        ("reading: read down".into(), Box::new(read_down)),
        played("reading", &["reader-reply"]),
        played("reading", &["reader-reply", "composer-1-pop-out"]),
        played("reading", &["reader-reply", "composer-1-kind", "composer-1-answer-forward"]),
        ("browsing: newer mail".into(), Box::new(newer_mail)),
        ("compose: attach files".into(), Box::new(files_attached)),
        ("calendar-schedule: new event beside it".into(), Box::new(event_beside_the_page)),
        scrolled_on("calendar-month", "month-weeks"),
        scrolled_on("calendar-year", "year"),
    ];
    motion_gate::gate_rows(cells, ALLOW);
}
