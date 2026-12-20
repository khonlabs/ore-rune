//! The accent the person chose taking ember's place, a setting in memory standing in for the
//! system's.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use ore_ui::{Contrast, PaneStyle, srgb};
use rune::Color;
use rune::Runtime;

use super::*;
use crate::testing::{demo, settle, window};

/// The system's record for a test: an accent chosen, or each app left its own, as the test says.
#[derive(Default)]
struct Setting(AtomicBool);

impl Setting {
    fn choose(&self, chosen: bool) {
        self.0.store(chosen, Ordering::Relaxed);
    }
}

impl AccentSetting for Setting {
    fn chosen(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The demo in a window, following the accent `setting` says.
fn following(setting: &Arc<Setting>) -> (Runtime<App>, Receiver<()>) {
    let mut app = demo();
    app.follow_accent(setting.clone());
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken)
}

/// The accent chosen, in the colours the system has for it.
fn chosen() -> Accent {
    Accent::Chosen(rune::system_accent())
}

/// Ore's signal on a light page and a dark one.
fn signals(rt: &Runtime<App>) -> [Color; 2] {
    [false, true].map(|dark| rt.state.theme.scheme(dark, Contrast::Standard, PaneStyle::Separate).signal)
}

#[test]
fn an_accent_the_person_chose_takes_embers_place() {
    let setting = Arc::new(Setting::default());
    setting.choose(true);
    let (rt, _) = following(&setting);
    assert_eq!(rt.state.theme.accent(), chosen());
    let accent = rune::system_accent();
    assert_eq!(signals(&rt), [accent.accent(false), accent.accent(true)]);
}

#[test]
fn left_to_each_app_ore_keeps_its_ember() {
    let (rt, _) = following(&Arc::new(Setting::default()));
    assert_eq!(rt.state.theme.accent(), Accent::Ore);
    assert_eq!(signals(&rt), [srgb(0xE8501C), srgb(0xFF6B3D)]);
}

#[test]
fn back_at_the_front_ore_asks_again() {
    let setting = Arc::new(Setting::default());
    let (mut rt, woken) = following(&setting);
    setting.choose(true);
    settle(&mut rt, &woken);
    assert_eq!(rt.state.theme.accent(), Accent::Ore, "chosen in another app, while Ore was behind it");
    rt.update(|app, tx| app.focus(true, tx));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.theme.accent(), chosen());
    setting.choose(false);
    rt.update(|app, tx| app.focus(true, tx));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.theme.accent(), Accent::Ore, "Multicolor again");
}

#[test]
fn a_run_that_leaves_the_persons_own_alone_keeps_ember() {
    let (mut rt, woken) = window(demo());
    rt.update(|app, tx| app.focus(true, tx));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.theme.accent(), Accent::Ore);
}
