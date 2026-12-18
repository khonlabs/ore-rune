//! Settings › General › Updates: which Ore this is, and keeping it current. The host's updater
//! looks at Khon Labs' release feed on its own now and then, and when the person asks; a newer
//! Ore downloads unasked and goes in when Ore quits, or at once with Restart to Update. A copy
//! that can't replace itself (run from where it was downloaded, say) offers the newer Ore's
//! download instead.
//!
//! [`Updates`] is where that stands, as the host's updater last said it: this feature only draws
//! it, and says what the person can do about it now ([`Updates::offer`]) wherever Ore offers it:
//! the row, the button at the foot of the sidebar ([`button`]) while a newer Ore waits for them,
//! and the host's menu bar.

use ore_ui::icons;
use ore_ui::settings::setting_with_detail;
use ore_ui::space;
use rune::{El, col, icon, text};
use rune_kit::{Button, ButtonVariant, Kit, Loader, Progress, State as Enabled};

use crate::SettingsHost;

/// The side of the sidebar button's glyph, and of the loader in its place, in points.
const GLYPH: f32 = 16.0;

/// The height of the download's bar under the row's words, in points: a hairline that reads as
/// progress, not as a control.
const BAR: f32 = 4.0;

/// What the last look at the feed found, while nothing is on its way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Last {
    /// Nothing yet, or nothing the person asked to hear.
    Unknown,
    /// This copy is the latest.
    Latest,
    /// The look the person asked for, the download or the install failed, saying why.
    Failed(String),
}

/// Where keeping this copy current stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// Nothing on its way.
    Idle(Last),
    /// Asking the feed.
    Checking,
    /// Downloading and checking Ore `version`, `done` of it so far (0 to 1) once its size is known.
    Downloading { version: String, done: Option<f32> },
    /// Ore `version` is downloaded and checked: it goes in when Ore quits, or at once on Restart.
    Ready(String),
    /// Putting Ore `version` in place.
    Installing(String),
    /// Ore `version` is in place; this copy goes on until it restarts into it.
    Installed(String),
    /// Ore `version` is out, which this copy can't put in its own place: the person downloads it.
    Download(String),
}

/// This copy's version, and where keeping it current stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Updates {
    this: String,
    phase: Phase,
}

/// What the person can do about updates now, wherever Ore offers it: the row, the button at the
/// foot of the sidebar, the menu bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer<'a> {
    /// Look for a newer Ore.
    Check,
    /// Nothing, until the look or the download on its way settles.
    Wait,
    /// Restart into Ore `version`, downloaded and checked or already in place.
    Restart(&'a str),
    /// Nothing, while Ore `version` goes in.
    Installing(&'a str),
    /// Download Ore `version` by hand: this copy can't put it in its own place.
    Download(&'a str),
}

impl Updates {
    /// A copy at version `this`, where `phase` says keeping it current stands.
    pub fn new(this: impl Into<String>, phase: Phase) -> Self {
        Self { this: this.into(), phase }
    }

    pub fn version(&self) -> &str {
        &self.this
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// What the person can do about updates now.
    pub fn offer(&self) -> Offer<'_> {
        match &self.phase {
            Phase::Idle(_) => Offer::Check,
            Phase::Checking | Phase::Downloading { .. } => Offer::Wait,
            Phase::Ready(version) | Phase::Installed(version) => Offer::Restart(version),
            Phase::Installing(version) => Offer::Installing(version),
            Phase::Download(version) => Offer::Download(version),
        }
    }

    /// Where keeping this copy current stands, in a sentence for the person, and whether it warns.
    fn status(&self) -> (String, bool) {
        match &self.phase {
            Phase::Idle(Last::Unknown) => {
                ("Ore checks for updates on its own and installs them when you quit.".to_owned(), false)
            }
            Phase::Idle(Last::Latest) => ("Ore is up to date.".to_owned(), false),
            Phase::Idle(Last::Failed(why)) => (format!("Couldn’t update Ore: {why}"), true),
            Phase::Checking => ("Checking for updates…".to_owned(), false),
            Phase::Downloading { version, done: Some(done) } => {
                (format!("Downloading Ore {version}… {}%", (done * 100.0).round()), false)
            }
            Phase::Downloading { version, done: None } => (format!("Downloading Ore {version}…"), false),
            Phase::Ready(version) => (format!("Ore {version} is ready. It goes in when you quit Ore, or now."), false),
            Phase::Installing(version) => (format!("Installing Ore {version}…"), false),
            Phase::Installed(version) => (format!("Ore {version} is installed. Restart Ore to use it."), false),
            Phase::Download(version) => {
                (format!("Ore {version} is out. This copy can’t replace itself: download it instead."), false)
            }
        }
    }
}

/// The row: this copy's version, where keeping it current stands, the download's progress while
/// one is on its way, and what the person can do.
pub(crate) fn view<H: SettingsHost>(updates: &Updates, k: &Kit) -> El {
    let (words, warns) = updates.status();
    let words = text(words)
        .font(k.ty.caption())
        .color(if warns { k.c.warning.fg } else { k.c.text_muted })
        .wrap()
        .key("settings-updates-words");
    let detail = match updates.phase() {
        Phase::Downloading { done, .. } => {
            let bar = Progress::new(*done).height(BAR).color(k.c.bg_accent).build(k).key("settings-updates-progress");
            col().w_full().gap(space::XS).child(words).child(bar)
        }
        _ => col().w_full().child(words),
    };
    let control = match updates.offer() {
        Offer::Restart(_) => Button::new("Restart to Update")
            .variant(ButtonVariant::Submit)
            .on_press(|host: &mut H| host.install_update())
            .build(k)
            .key("settings-updates-restart"),
        Offer::Download(_) => Button::new("Download")
            .on_press(|host: &mut H| host.install_update())
            .build(k)
            .key("settings-updates-download"),
        offer => {
            let mut button = Button::new("Check Now").on_press(|host: &mut H| host.check_for_updates());
            if offer != Offer::Check {
                button = button.state(Enabled::Disabled);
            }
            button.build(k).key("settings-updates-check")
        }
    };
    setting_with_detail(k, &format!("Ore {}", updates.this), detail.key("settings-updates-detail"), control)
}

/// The button at the foot of the sidebar while a newer Ore waits for the person: Restart to Update
/// once it is downloaded, a loader in its glyph's place while it goes in, Download Update where
/// this copy can't put it in its own place. None otherwise: looks and downloads go on unseen, and
/// the row tells how they went. Its tooltip says what the row does.
pub(crate) fn button<H: SettingsHost>(updates: &Updates, k: &Kit) -> Option<El> {
    let glyph = || icon(&icons::UPDATE, GLYPH).color(k.c.icon_accent);
    let (title, button) = match updates.offer() {
        Offer::Restart(_) => {
            let title = "Restart to Update";
            (title, Button::new(title).leading(glyph()).on_press(|host: &mut H| host.install_update()))
        }
        Offer::Installing(_) => {
            let title = "Installing Update…";
            let loader = Loader::new().size(GLYPH).color(k.c.icon_muted).build(k);
            (title, Button::new(title).leading(loader).state(Enabled::Disabled))
        }
        Offer::Download(_) => {
            let title = "Download Update";
            (title, Button::new(title).leading(glyph()).on_press(|host: &mut H| host.install_update()))
        }
        Offer::Check | Offer::Wait => return None,
    };
    let (help, _) = updates.status();
    let built = button
        .variant(ButtonVariant::GhostMuted)
        .help(help)
        // The label takes the room left, so the button reads from its start as a sidebar row does.
        .label_with(move |font, ink| text(title).font(font).color(ink).truncate().grow(1.0).min_w(0.0))
        .build(k);
    Some(built.key("update-button").w_full())
}

#[cfg(test)]
mod tests;
