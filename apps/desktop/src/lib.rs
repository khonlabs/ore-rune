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

use ore_ui::keys::follow_input_source;
use rune::{AppSpec, Chrome};

pub use app::App;

/// The window's opening size and the smallest it resizes to, in points.
const SIZE: (f32, f32) = (1200.0, 760.0);
const MIN_SIZE: (f32, f32) = (720.0, 480.0);

/// The longest a `--settle` snapshot waits for bodies and pictures to come in.
const SETTLE: Duration = Duration::from_secs(10);

/// Ore's window as it and its tests build it: what it shows, how it takes keys and how it takes in
/// what other threads finished.
fn spec() -> AppSpec<App> {
    AppSpec { poll: Some(App::poll), on_key: Some(shell::on_key), ..AppSpec::new("Ore", SIZE, App::new, shell::view) }
}

/// `app`, hearing what the system tells of itself and of its window, as Ore's and its tests' do.
fn hearing(app: rune::App<App>) -> rune::App<App> {
    app
        // Back at the front, Ore looks again at what may have changed behind its back.
        .on_focus(App::focus)
        // Woken from sleep, Ore reaches each server anew at once.
        .on_power(App::power)
        // So it does as its network comes up or changes.
        .on_network_change(App::network)
        // Shortcuts are read by the layout the person types on.
        .on_input_source_change(|_, source, _| follow_input_source(&source))
        // What quitting would lose is asked about first, and what it would cut short waited for.
        .on_quit_request_with_reason(App::may_quit)
        // Whichever comes first writes what is left to save; the other finds the mail closed.
        .on_quit(App::close)
        .on_close(App::close)
}

/// The icon resource Ore's Windows program carries (`build.rs`), which its windows show.
#[cfg(target_os = "windows")]
const ICON_RESOURCE: u16 = 1;

/// Opens Ore's main window and runs until it closes.
pub fn run() {
    // Started by the updater, to say which Ore it downloaded or to put it in place, or on Windows as
    // Ore's uninstaller: that is all this process does.
    if let Some(copy) = app::this_copy() {
        app::warm_if_asked(&copy);
        ore_update::run_if_asked(&copy, app::data_dir);
    }
    // A second launch hands its links to the Ore already running and goes, before it touches the mail
    // (`App::new`). Snapshots and scripts run beside it.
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
    }
    // Keeping this copy current, in Settings, where it runs from Ore's app on a Mac, from where
    // Ore's installer put it on a PC, or from Ore's AppImage on Linux. Snapshots and scripts leave
    // the release feed alone: their scenes bring their own.
    if !rune::is_headless()
        && let Some(copy) = app::this_copy()
    {
        let quit = app::quit_for_update(app.handle());
        handle.update(move |app, _| app.offer_updates(move |waker| ore_update::start(&copy, quit, waker)));
    }
    hearing(app)
        .chrome(chrome)
        // The window, each time the system makes it, for its icon to count the mail unread.
        .on_window(move |window| {
            let window = window.clone();
            handle.update(move |app, _| app.icon.attach(window));
        })
        .settle_ready(SETTLE, App::is_settled)
        // A `mailto:` link the system opens with Ore, the one that launched it included.
        .on_open_url(App::open_url)
        // Where the window is, for it to open there next time.
        .on_placement(App::placed)
        .run();
}
