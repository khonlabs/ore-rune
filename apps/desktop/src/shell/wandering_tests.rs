//! The window under a hand that goes anywhere: what a person could do in it, drawn at random and done
//! while what came before still moves, so that everything taken out of the window and put back is
//! taken out and put back at every moment there is. Whenever the window comes to rest, all in it lies
//! where its layout has it, and nothing is left of what has gone.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use ore_feature_message_list as message_list;
use rune::{ElementInfo, Key, Mods, Runtime};

use crate::SIZE;
use crate::app::{App, Half};
use crate::testing::{command, press, scene, settle, shift_command, window};

/// Where a run starts: what most of the others build on.
const STARTS: [&str; 10] = [
    "browsing",
    "reading",
    "reading-chat",
    "reading-joined",
    "side-by-side",
    "calendar-week",
    "calendar-month",
    "calendar-year",
    "assistant",
    "compose",
];
/// How many runs there are, each from a seed of its own.
const RUNS: u64 = 6;
/// How much a run does.
const ACTS: usize = 60;
/// How many frames whatever leaves the window has gone in.
const LONGEST: usize = 60;
/// Windows a person may have, from the narrowest: panes come, go and share the width anew.
const SIZES: [(f32, f32); 5] = [SIZE, (1600.0, 1000.0), (980.0, 700.0), (760.0, 640.0), (560.0, 480.0)];
/// Keys pressed by themselves: Ore's own, and those of every list, field and dialog.
const SINGLES: [&str; 24] = [
    "c", "/", "z", "x", "j", "k", "o", "u", "e", "r", "a", "f", "s", ";", "?", "g", "i", "*", "n", "t", "d", "w", "m",
    "y",
];
const NAMED: [Key; 10] = [
    Key::Up,
    Key::Down,
    Key::Left,
    Key::Right,
    Key::Enter,
    Key::Escape,
    Key::Escape,
    Key::Tab,
    Key::Backspace,
    Key::Home,
];
const CHORDS: [char; 13] = ['n', 'r', 'j', 't', 'z', 'a', ',', 'f', '1', '2', '3', '+', '-'];
const SHIFTED: [char; 2] = ['b', 'n'];
/// Panes that float over the others in a narrow window, carried in and out of it beside their layout.
const FLOATING: [&str; 2] = ["sidebar-pane/pane-content", "calendar-details"];
/// Of [`ElementInfo::live_intent`]: a live binding carries the element, or what holds it.
const CARRIED: u32 = 1;

/// Draws numbers from a seed, the same ones each time (xorshift).
struct Dice(u64);

impl Dice {
    /// One of the numbers from 0 up to `count`, that left out.
    fn below(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % count as u64).unwrap()
    }

    fn one_of<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }
}

/// A window, the hand on it, and what it has done there.
struct Wandering {
    rt: Runtime<App>,
    woken: Receiver<()>,
    dice: Dice,
    size: (f32, f32),
    did: Vec<String>,
}

impl Wandering {
    fn new(seed: u64) -> Self {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let start = *dice.one_of(&STARTS);
        Self::at(start, dice)
    }

    fn at(start: &str, dice: Dice) -> Self {
        let (mut rt, woken) = window(scene(start));
        settle(&mut rt, &woken);
        Self { rt, woken, dice, size: SIZE, did: vec![start.to_owned()] }
    }

    /// Does something a person could, and lets a moment go by, seldom long enough to come to rest.
    fn act(&mut self) {
        match self.dice.below(20) {
            0..=8 => self.press_something(),
            9..=10 => self.right_click_something(),
            11..=13 => self.press_a_key(),
            14 => self.turn_the_wheel(),
            15 => self.drag_something(),
            16 => self.resize(),
            17..=18 => self.come_from_outside(),
            _ => self.leave_it(),
        }
        let frames = *self.dice.one_of(&[0, 0, 1, 2, 5, 12, 30]);
        self.play(frames);
    }

    fn note(&mut self, what: String) {
        self.did.push(what);
    }

    /// What takes a press now, in sight.
    fn pressable(&mut self) -> Option<ElementInfo> {
        let in_sight = |e: &ElementInfo| {
            let [x, y, w, h] = e.visible;
            w >= 4.0 && h >= 4.0 && x + w > 0.0 && y + h > 0.0
        };
        let mut all = self.rt.elements();
        all.retain(|e| !e.exiting && !e.inert && !e.disabled && in_sight(e));
        all.retain(|e| e.focusable || matches!(e.role, "button" | "tab" | "menuitem" | "option" | "radio" | "link"));
        all.sort_by(|one, other| one.path.cmp(&other.path));
        (!all.is_empty()).then(|| all.swap_remove(self.dice.below(all.len())))
    }

    fn middle(element: &ElementInfo) -> (f32, f32) {
        let [x, y, w, h] = element.visible;
        (x + w / 2.0, y + h / 2.0)
    }

    fn press_something(&mut self) {
        let Some(element) = self.pressable() else { return };
        let held = *self.dice.one_of(&[0, 0, 3]);
        self.press(&element, held);
    }

    fn press(&mut self, element: &ElementInfo, held: usize) {
        self.note(format!("press {}", element.path));
        let (x, y) = Self::middle(element);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.play(held);
        self.rt.pointer_up(x, y);
    }

    fn right_click_something(&mut self) {
        let Some(element) = self.pressable() else { return };
        self.note(format!("right-click {}", element.path));
        let (x, y) = Self::middle(&element);
        self.rt.pointer_move(x, y);
        self.rt.secondary_down(x, y);
        self.rt.secondary_up(x, y);
    }

    fn press_a_key(&mut self) {
        let text = |c: char| Key::Text(c.to_string());
        let (key, mods) = match self.dice.below(6) {
            0..=1 => (Key::Text((*self.dice.one_of(&SINGLES)).to_owned()), Mods::default()),
            2..=3 => (self.dice.one_of(&NAMED).clone(), Mods::default()),
            4 => (text(*self.dice.one_of(&CHORDS)), command()),
            _ => (text(*self.dice.one_of(&SHIFTED)), shift_command()),
        };
        self.note(format!("key {key:?} {mods:?}"));
        press(&mut self.rt, key, mods);
    }

    fn turn_the_wheel(&mut self) {
        let (x, y) = self.somewhere();
        let by = *self.dice.one_of(&[-900.0, -240.0, -40.0, 120.0, 2000.0]);
        self.note(format!("wheel {by} at {x}, {y}"));
        self.rt.wheel(x, y, by);
    }

    fn somewhere(&mut self) -> (f32, f32) {
        let (wide, tall) = self.size;
        let across = self.dice.below(wide as usize) as f32;
        (across, self.dice.below(tall as usize) as f32)
    }

    /// Takes hold of something that is carried or dragged, or of anything, and lets it go elsewhere.
    fn drag_something(&mut self) {
        let carried = |e: &ElementInfo| !e.exiting && (e.role == "separator" || e.path.ends_with("grip"));
        let mut grips = self.rt.elements();
        grips.retain(carried);
        grips.sort_by(|one, other| one.path.cmp(&other.path));
        let (from, what) = match grips.is_empty() || self.dice.below(3) == 0 {
            false => {
                let grip = grips.swap_remove(self.dice.below(grips.len()));
                (Self::middle(&grip), grip.path)
            }
            true => (self.somewhere(), "anything".to_owned()),
        };
        let to = self.somewhere();
        self.note(format!("drag {what} from {from:?} to {to:?}"));
        self.rt.pointer_move(from.0, from.1);
        self.rt.pointer_down(from.0, from.1);
        for step in 1..=4_u8 {
            let gone = f32::from(step) / 4.0;
            self.rt.pointer_move(from.0 + (to.0 - from.0) * gone, from.1 + (to.1 - from.1) * gone);
            self.play(1);
        }
        self.rt.pointer_up(to.0, to.1);
    }

    fn resize(&mut self) {
        let size = *self.dice.one_of(&SIZES);
        self.drag_edges_to(size);
    }

    /// The window's edges dragged until it is `size`, in a few frames.
    fn drag_edges_to(&mut self, size: (f32, f32)) {
        self.note(format!("resize {size:?}"));
        let from = std::mem::replace(&mut self.size, size);
        for step in 1..=4_u8 {
            let gone = f32::from(step) / 4.0;
            let on_the_way = (from.0 + (size.0 - from.0) * gone, from.1 + (size.1 - from.1) * gone);
            self.rt.set_viewport(on_the_way, 2.0);
            self.play(0);
        }
    }

    /// What no hand in the window did: a notification clicked, another half of Ore asked for.
    fn come_from_outside(&mut self) {
        let rows = message_list::rows(&self.rt.state).to_vec();
        let half = *self.dice.one_of(&Half::ALL);
        let row = (!rows.is_empty()).then(|| rows[self.dice.below(rows.len())]);
        match (self.dice.below(4), row) {
            (0..=1, Some(message)) => {
                self.note(format!("go to {message:?}"));
                self.rt.update(|app, _| app.go_to(message));
            }
            (2, Some(message)) => {
                self.note(format!("open {message:?}"));
                self.rt.update(|app, _| app.open_message(message));
            }
            _ => {
                self.note(format!("show {half:?}"));
                self.rt.update(|app, _| app.show_half(half));
            }
        }
    }

    /// Nobody does anything for a while: the window comes to rest and gives back what it doesn't need.
    fn leave_it(&mut self) {
        self.note("leave it".to_owned());
        self.come_to_rest();
        self.rt.rest();
    }

    fn play(&mut self, frames: usize) {
        for _ in 0..=frames {
            self.rt.frame(1.0 / 60.0);
            self.take_in();
        }
    }

    /// Has the window take in all it asked for, no time passing for it.
    fn take_in(&mut self) {
        while !self.rt.state.is_settled() {
            self.woken.recv_timeout(Duration::from_secs(10)).expect("finished work wakes the window");
            self.rt.frame(0.0);
        }
    }

    /// Lets everything land, and says what is left of what has gone, and what lies elsewhere than its
    /// layout has it. What goes is given the time it takes: Rune told to settle would take it all.
    fn come_to_rest(&mut self) {
        self.play(LONGEST);
        let elements = self.rt.elements();
        let left = left_behind(&elements);
        assert!(left.is_empty(), "left behind: {left:#?}");
        for _ in 0..3 {
            self.rt.settle_all();
            self.play(0);
        }
        let astray = astray(&self.rt.elements());
        assert!(astray.is_empty(), "astray: {astray:#?}");
    }
}

/// Which of `elements` still show though what held them has gone.
fn left_behind(elements: &[ElementInfo]) -> Vec<&str> {
    let there: HashSet<&str> = elements.iter().map(|e| e.path.as_str()).collect();
    let is_held = |path: &str| path.rsplit_once('/').is_none_or(|(holder, _)| there.contains(holder));
    let shows = |e: &&ElementInfo| e.visible[2] > 0.0 && e.visible[3] > 0.0;
    elements.iter().filter(shows).map(|e| e.path.as_str()).filter(|path| !is_held(path)).collect()
}

/// Which of `elements`, all at rest, are drawn elsewhere than their layout has them, how far their
/// scroll viewports carry them and how far they stick aside.
fn astray(elements: &[ElementInfo]) -> Vec<String> {
    // What sticks takes its children along. A parent comes before its children.
    let mut stuck: Vec<[f32; 2]> = Vec::with_capacity(elements.len());
    let mut astray = Vec::new();
    for e in elements {
        let [across, down] = e.parent.and_then(|parent| stuck.get(parent)).copied().unwrap_or_default();
        let held = [across + e.stuck_xy[0], down + e.stuck_xy[1]];
        stuck.push(held);
        // All the rows of a list built as they come near draw nothing together, and lie from a mark on the
        // way down a long one.
        if e.virtual_extent {
            continue;
        }
        // A scroll bar is put where its list is drawn, with no layout of its own.
        let is_laid_out = e.target[2] > 0.0 || e.target[3] > 0.0;
        let floats = FLOATING.iter().any(|pane| e.path.contains(pane));
        // The header held at the top of the list, say, which the scroll moves.
        let carried = e.live_intent & CARRIED != 0;
        if e.exiting || e.flying || e.scale != 1.0 || floats || carried || !is_laid_out {
            continue;
        }
        let laid =
            [e.target[0] - e.scrolled[0] + held[0], e.target[1] - e.scrolled[1] + held[1], e.target[2], e.target[3]];
        // What hangs from a button over the window goes where the button does: laid out again once its page
        // came to rest, its place has the page's scroll in it already.
        let hangs = !e.path.starts_with("kit-root/shell/");
        let lies_at = |place: [f32; 4]| e.rect.iter().zip(place).all(|(at, to)| (at - to).abs() <= 0.5);
        if !lies_at(laid) && !(hangs && lies_at(e.target)) {
            astray.push(format!("{} at {:?}, not {laid:?}", e.path, e.rect));
        }
    }
    astray
}

/// Whether the window held all through the run of `seed`, which tells what it did where it didn't.
fn holds(seed: u64) -> bool {
    let mut wandering = Wandering::new(seed);
    let held = catch_unwind(AssertUnwindSafe(|| {
        for _ in 0..ACTS {
            wandering.act();
        }
        wandering.come_to_rest();
    }));
    if held.is_err() {
        eprintln!("run {seed}: {:#?}", wandering.did);
    }
    held.is_ok()
}

/// `ORE_RUNS` in the environment makes it so many times as many runs, to try another Rune by.
#[test]
fn the_window_holds_whatever_the_person_does_in_it() {
    let times: u64 = rune::env::var("ORE_RUNS").and_then(|times| times.parse().ok()).unwrap_or(1);
    let wrong: Vec<u64> = (0..RUNS * times).filter(|&seed| !holds(seed)).collect();
    assert!(wrong.is_empty(), "runs {wrong:?} went wrong");
}

/// A row pressed loses its ring as its message opens. A window made too narrow for the list at that very
/// moment takes the ring with the list.
#[test]
fn what_a_row_loses_goes_with_its_list() {
    let mut hand = Wandering::at("reading", Dice(1));
    hand.drag_edges_to((760.0, 860.0));
    hand.play(40);
    let unread =
        |e: &&ElementInfo| e.role == "option" && e.label.as_deref().is_some_and(|name| name.starts_with("Unread"));
    let row = hand.rt.elements().iter().find(unread).cloned().expect("an unread row beside the page");
    hand.press(&row, 0);
    hand.drag_edges_to((400.0, 860.0));
    hand.come_to_rest();
}
