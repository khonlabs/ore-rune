use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;

use rune::{Key, Mods, Runtime};

use super::*;
use crate::testing::{click, demo, press, settle, type_text, window};

/// A system whose dictation starts, or doesn't.
struct System {
    able: bool,
    started: AtomicUsize,
}

impl System {
    fn started(&self) -> usize {
        self.started.load(Ordering::Relaxed)
    }
}

impl StartsDictation for System {
    fn start(&self) -> bool {
        self.started.fetch_add(1, Ordering::Relaxed);
        self.able
    }
}

/// A window on a new tab's home, the keyboard put away, over a system that is `able` to dictate.
fn window_over(able: bool) -> (Runtime<App>, Receiver<()>, Arc<System>) {
    let system = Arc::new(System { able, started: AtomicUsize::new(0) });
    let mut app = demo();
    app.new_tab();
    app.offer_dictation(system.clone());
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    press(&mut rt, Key::Escape, Mods::default());
    assert!(!home::wants_keyboard(&rt.state));
    (rt, woken, system)
}

/// Presses the microphone, and draws what comes of it.
fn speak(rt: &mut Runtime<App>, woken: &Receiver<()>) {
    click(rt, woken, "home-dictate");
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// Whether the page says how the person starts dictation.
fn explains(rt: &Runtime<App>) -> bool {
    rt.elements().iter().any(|element| element.text.as_deref().is_some_and(|text| text.contains("and speak")))
}

#[test]
fn the_microphone_starts_the_systems_dictation_once_the_field_has_the_keyboard() {
    let (mut rt, woken, system) = window_over(true);
    speak(&mut rt, &woken);
    assert_eq!(system.started(), 1, "once, however many frames follow");
    assert!(!explains(&rt), "there is nothing to explain");
    // What the system hears it types where the keyboard is.
    type_text(&mut rt, "what did Ploy say");
    assert!(rt.find("home-suggestions").is_some());

    speak(&mut rt, &woken);
    assert_eq!(system.started(), 2, "and again, with the keyboard there already");
}

#[test]
fn where_dictation_doesnt_start_the_page_says_how_the_person_starts_it() {
    let (mut rt, woken, system) = window_over(false);
    speak(&mut rt, &woken);
    assert_eq!(system.started(), 1);
    assert!(explains(&rt));
}

#[test]
fn dictation_asked_for_on_a_page_left_at_once_starts_nowhere_else() {
    let (mut rt, woken, system) = window_over(true);
    rt.update(|app, _| {
        assert!(app.dictate());
        app.open_scope(ore_core::Scope::AllInboxes);
    });
    settle(&mut rt, &woken);
    type_text(&mut rt, "j");
    assert_eq!(system.started(), 0);
}
