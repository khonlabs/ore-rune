//! Ore's desktop app: the composition root. It owns the app state, implements each feature's host
//! trait over it, and lays the features out in the window shell. Features never see each other;
//! they meet only here.

#![forbid(unsafe_code)]

mod app;
mod hosts;
mod shell;
#[cfg(test)]
mod testing;

use std::time::Duration;

use ore_ui::window::SYSTEM_BACKDROP;
use rune::{AppSpec, Chrome};

pub use app::App;

/// The window's opening size and the smallest it resizes to, in points.
/// How large the window first opens: wide enough to write a message beside the list, the page and
/// the sidebar.
const SIZE: (f32, f32) = (1280.0, 760.0);
const MIN_SIZE: (f32, f32) = (720.0, 480.0);

/// The longest a `--settle` snapshot waits for bodies and pictures to come in.
const SETTLE: Duration = Duration::from_secs(10);

/// Ore's window as it and its tests build it: what it shows, how it takes keys and how it takes in
/// what other threads finished.
fn spec() -> AppSpec<App> {
    AppSpec { poll: Some(App::poll), on_key: Some(shell::on_key), ..AppSpec::new("Ore", SIZE, App::new, shell::view) }
}

/// The icon resource Ore's Windows program carries (`build.rs`), which its windows show.
#[cfg(target_os = "windows")]
const ICON_RESOURCE: u16 = 1;

/// Opens Ore's main window and runs until it closes.
pub fn run() {
    // On Windows a second launch hands its links to the Ore already running and goes. Snapshots
    // and scripts run beside it.
    #[cfg(target_os = "windows")]
    if !rune::is_headless() && !app::only_instance() {
        return;
    }
    #[cfg(target_os = "windows")]
    rune::set_app_icon_resource(ICON_RESOURCE);
    #[cfg(target_os = "linux")]
    app::name_windows();
    // Ore's name on its notifications, which the system takes before any window opens. Snapshots
    // and scripts leave the system alone.
    if !rune::is_headless() {
        app::register_notifications();
    }
    // Start the GPU device and shaders while the event loop and window come up.
    rune::prewarm_gpu();
    // Content runs under the title bar; the traffic lights sit centred on the top bar.
    let chrome = Chrome { full_size_content: true, traffic_lights: Some((16.0, 17.0)), drag_regions: true };
    // Ore is made before its window, which then opens where the last one was left.
    let ore = App::new();
    let placement = ore.opening_placement();
    let mut app =
        rune::App::new(AppSpec { min_size: Some(MIN_SIZE), scenes: app::SCENES, setup: Some(App::setup), ..spec() })
            .init(move || ore);
    if let Some(placement) = placement {
        app = app.window_placement(placement);
    }
    let handle = app.handle();
    // The menu bar, where the system has one. Not on Windows, where it would be a classic menu bar
    // hung under the title bar, which Ore's own toolbar does without.
    if !cfg!(target_os = "windows") {
        let menus = app.handle();
        handle.update(move |app, _| app.menu_bar.attach(menus));
    }
    // Which app opens email links, in Settings, where the system says and lets Ore become it.
    // Snapshots and scripts leave the system alone: their scenes bring their own.
    #[cfg(target_os = "macos")]
    if !rune::is_headless() {
        let links = std::sync::Arc::new(app::LaunchServices::new(app.handle()));
        handle.update(move |app, _| app.offer_mail_app(links));
        // The system's dictation, which home's microphone starts.
        handle.update(|app, _| app.offer_dictation(std::sync::Arc::new(app::EditMenu)));
    }
    // Keeping this copy current, in Settings, where it runs from Ore's app on a Mac, from where
    // Ore's installer put it on a PC, or from Ore's AppImage on Linux. Snapshots and scripts leave
    // the release feed alone: their scenes bring their own.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    if !rune::is_headless()
        && let Some(software) = app::khon_labs()
    {
        handle.update(move |app, _| app.offer_updates(software));
    }
    app.chrome(chrome)
        // The window lets a little of the desktop through, blurred (`ore_ui::window`).
        .transparent(true)
        .window_backdrop(SYSTEM_BACKDROP)
        // The window, each time the system makes it, for its icon to count the mail unread.
        .on_window(move |window| {
            let window = window.clone();
            handle.update(move |app, _| app.icon.attach(window));
        })
        .settle_ready(SETTLE, App::is_settled)
        // A `mailto:` link the system opens with Ore, the one that launched it included.
        .on_open_url(App::open_url)
        // Back at the front, Ore looks again at what may have changed behind its back.
        .on_focus(App::focus)
        // Where the window is, for it to open there next time.
        .on_placement(App::placed)
        // Woken from sleep, Ore tries each server again at once.
        .on_power(App::power)
        // Whichever comes first writes what is left to save; the other finds the mail closed.
        .on_quit(App::close)
        .on_close(App::close)
        .run();
}
