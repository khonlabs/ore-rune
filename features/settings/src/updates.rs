//! Settings › General › Updates: which Ore this is, and keeping it current. The host checks Khon
//! Labs' release feed on its own now and then, and when the person asks; a newer Ore downloads
//! unasked and goes in when Ore quits, or at once with Restart to Update. A copy that can't replace
//! itself (built from source, run from where it was downloaded) says a newer Ore is out and links
//! to its download.
//!
//! [`Updates`] is the record of where that stands; its [`step`](Updates::step) answers each
//! [`Event`] with the [`Effect`] the host carries out, and its [`offer`](Updates::offer) is what
//! the person can do about it now, wherever Ore offers it: the row, the button at the foot of the
//! sidebar ([`button`]) while a newer Ore waits for them, and the host's menu bar.

use ore_core::document::Href;
use ore_ui::icons;
use ore_ui::settings::setting_with_detail;
use rune::{El, Tx, icon, text};
use rune_kit::{Button, ButtonVariant, Kit, Loader, State as Enabled};

use crate::SettingsHost;

/// The side of the sidebar button's glyph, and of the loader in its place, in points.
const GLYPH: f32 = 16.0;

/// A newer Ore than this copy, as the feed offers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newer {
    pub version: String,
    /// Where it is downloaded by hand.
    pub page: Href,
    /// Why this copy can't put it in its own place, in words for the person, if it can't.
    pub held: Option<String>,
}

/// What the last look at the feed found, while nothing newer is on its way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Last {
    /// Nothing yet, or nothing the person asked to hear.
    Unknown,
    /// This copy is the latest.
    Latest,
    /// A newer Ore is out that this copy can't put in its own place. Ore goes on looking: a newer
    /// one still, or one it can take, may come out.
    Held(Newer),
    /// The look the person asked for, or the download, failed, saying why.
    Failed(String),
}

/// Where keeping this copy current stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    /// Nothing on its way.
    Idle(Last),
    /// Asking the feed; `asked` when the person did, who then hears the answer, a failure
    /// included. Without them, a failure leaves what showed before, `last`.
    Checking { asked: bool, last: Last },
    /// Downloading and checking a newer Ore.
    Downloading(String),
    /// A newer Ore is downloaded and checked: it goes in when Ore quits, or at once on Restart.
    Ready(String),
    /// Putting it in place; `relaunch` when Ore opens it right after.
    Installing { version: String, relaunch: bool },
    /// It is in place, and Ore is going: what shows meanwhile is the install.
    Installed(String),
}

/// This copy's version, and where keeping it current stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Updates {
    this: String,
    phase: Phase,
}

/// What happens, or comes back from the host's work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The time to look again came.
    Due,
    /// The person asks to look now.
    Check,
    /// What the feed offers: a newer Ore, nothing newer, or why it couldn't be read.
    Found(Result<Option<Newer>, String>),
    /// The newer Ore downloaded and checked, or why not.
    Staged(Result<(), String>),
    /// The person asks to install it and open it now.
    Restart,
    /// Ore is quitting: a newer Ore downloaded goes in.
    Quit,
    /// It went in, or why not.
    Installed(Result<(), String>),
}

/// What the host does next.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub enum Effect {
    None,
    /// Ask the feed off the UI thread, and answer [`Event::Found`].
    Look,
    /// Download and check this version off the UI thread, and answer [`Event::Staged`].
    Download(String),
    /// Put the update in place and answer [`Event::Installed`]; then, when `relaunch`, open it.
    Install {
        relaunch: bool,
    },
    /// Ore is quitting while the update is put in place: wait for [`Event::Installed`] before
    /// going, so it isn't cut off halfway.
    AwaitInstall,
    /// It is in place: quit and open it.
    Relaunch,
    /// Putting it in place failed after the person asked to restart into it: tell them, wherever
    /// they are, in these words.
    Tell(String),
}

/// What the person can do about updates now, wherever Ore offers it: the row, the button at the
/// foot of the sidebar, the menu bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer<'a> {
    /// Look for a newer Ore.
    Check,
    /// Nothing, until the look or the download on its way settles.
    Wait,
    /// Restart into Ore `version`, downloaded and checked.
    Restart(&'a str),
    /// Nothing, while Ore `version` goes in.
    Installing(&'a str),
    /// Download a newer Ore by hand: this copy can't put it in its own place.
    Download(&'a Newer),
}

impl Updates {
    /// A copy at version `this`, nothing asked yet.
    pub fn new(this: impl Into<String>) -> Self {
        Self { this: this.into(), phase: Phase::Idle(Last::Unknown) }
    }

    pub fn version(&self) -> &str {
        &self.this
    }

    /// Whether anything is on its way: a look, a download or an install.
    pub fn is_busy(&self) -> bool {
        matches!(self.phase, Phase::Checking { .. } | Phase::Downloading(_) | Phase::Installing { .. })
    }

    /// What the person can do about updates now.
    pub fn offer(&self) -> Offer<'_> {
        match &self.phase {
            Phase::Idle(Last::Held(newer)) => Offer::Download(newer),
            Phase::Idle(_) => Offer::Check,
            Phase::Checking { .. } | Phase::Downloading(_) => Offer::Wait,
            Phase::Ready(version) => Offer::Restart(version),
            Phase::Installing { version, .. } | Phase::Installed(version) => Offer::Installing(version),
        }
    }

    /// Where keeping this copy current stands, in a sentence for the person, and whether it warns.
    fn status(&self) -> (String, bool) {
        match &self.phase {
            Phase::Idle(Last::Unknown) => {
                ("Ore checks for updates on its own and installs them when you quit.".to_owned(), false)
            }
            Phase::Idle(Last::Latest) => ("Ore is up to date.".to_owned(), false),
            Phase::Idle(Last::Held(newer)) => {
                let why = newer.held.as_deref().unwrap_or_default();
                (format!("Ore {} is out, but {why}.", newer.version), false)
            }
            Phase::Idle(Last::Failed(why)) => (failure(why), true),
            Phase::Checking { .. } => ("Checking for updates…".to_owned(), false),
            Phase::Downloading(version) => (format!("Downloading Ore {version}…"), false),
            Phase::Ready(version) => (format!("Ore {version} is ready. It goes in when you quit Ore, or now."), false),
            Phase::Installing { version, .. } | Phase::Installed(version) => {
                (format!("Installing Ore {version}…"), false)
            }
        }
    }

    /// Takes in `event`, saying what the host does about it.
    pub fn step(&mut self, event: Event) -> Effect {
        match (&self.phase, event) {
            (Phase::Idle(last), Event::Due) => self.look(false, last.clone()),
            (Phase::Idle(last), Event::Check) => self.look(true, last.clone()),
            (Phase::Checking { asked, last }, Event::Found(found)) => {
                let (asked, last) = (*asked, last.clone());
                self.found(found, asked, last)
            }
            (Phase::Downloading(version), Event::Staged(staged)) => {
                self.phase = match staged {
                    Ok(()) => Phase::Ready(version.clone()),
                    Err(why) => Phase::Idle(Last::Failed(why)),
                };
                Effect::None
            }
            (Phase::Ready(version), Event::Restart) => self.install(version.clone(), true),
            (Phase::Ready(version), Event::Quit) => self.install(version.clone(), false),
            // Quitting while Restart to Update puts it in place: it goes in first, and the next
            // launch, not Ore, opens it.
            (Phase::Installing { version, .. }, Event::Quit) => {
                self.phase = Phase::Installing { version: version.clone(), relaunch: false };
                Effect::AwaitInstall
            }
            (Phase::Installing { version, relaunch }, Event::Installed(Ok(()))) => {
                let relaunch = *relaunch;
                self.phase = Phase::Installed(version.clone());
                if relaunch { Effect::Relaunch } else { Effect::None }
            }
            // Ore stays as it was: the person who asked for the restart hears why, wherever they
            // are; one quitting has gone.
            (Phase::Installing { relaunch, .. }, Event::Installed(Err(why))) => {
                let told = relaunch.then(|| failure(&why));
                self.phase = Phase::Idle(Last::Failed(why));
                told.map_or(Effect::None, Effect::Tell)
            }
            // A look on its way, a download, one ready or in place: nothing to do until it settles.
            _ => Effect::None,
        }
    }

    fn look(&mut self, asked: bool, last: Last) -> Effect {
        self.phase = Phase::Checking { asked, last };
        Effect::Look
    }

    fn found(&mut self, found: Result<Option<Newer>, String>, asked: bool, last: Last) -> Effect {
        let (phase, effect) = match found {
            Ok(None) => (Phase::Idle(Last::Latest), Effect::None),
            Ok(Some(newer)) if newer.held.is_none() => {
                (Phase::Downloading(newer.version.clone()), Effect::Download(newer.version))
            }
            Ok(Some(newer)) => (Phase::Idle(Last::Held(newer)), Effect::None),
            Err(why) if asked => (Phase::Idle(Last::Failed(why)), Effect::None),
            // Offline, say: the person didn't ask, and the next look may well find it.
            Err(_) => (Phase::Idle(last), Effect::None),
        };
        self.phase = phase;
        effect
    }

    fn install(&mut self, version: String, relaunch: bool) -> Effect {
        self.phase = Phase::Installing { version, relaunch };
        Effect::Install { relaunch }
    }
}

/// What the person reads when keeping Ore current failed, `why`.
fn failure(why: &str) -> String {
    format!("Couldn’t update Ore: {why}.")
}

/// The row: this copy's version, where keeping it current stands, and what the person can do.
pub(crate) fn view<H: SettingsHost>(updates: &Updates, k: &Kit) -> El {
    let (words, warns) = updates.status();
    let detail = text(words)
        .font(k.ty.caption())
        .color(if warns { k.c.warning.fg } else { k.c.text_muted })
        .wrap()
        .key("settings-updates-detail");
    let control = match updates.offer() {
        Offer::Restart(_) => Button::new("Restart to Update")
            .variant(ButtonVariant::Submit)
            .on_press(|host: &mut H| host.restart_to_update())
            .build(k)
            .key("settings-updates-restart"),
        Offer::Download(newer) => {
            let page = newer.page.clone();
            Button::new("Download")
                .on_press(move |host: &mut H, tx: &mut Tx| host.open_link(&page, tx))
                .build(k)
                .key("settings-updates-download")
        }
        offer => {
            let mut button = Button::new("Check Now").on_press(|host: &mut H| host.check_for_updates());
            if offer != Offer::Check {
                button = button.state(Enabled::Disabled);
            }
            button.build(k).key("settings-updates-check")
        }
    };
    setting_with_detail(k, &format!("Ore {}", updates.this), detail, control)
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
            (title, Button::new(title).leading(glyph()).on_press(|host: &mut H| host.restart_to_update()))
        }
        Offer::Installing(_) => {
            let title = "Installing Update…";
            let loader = Loader::new().size(GLYPH).color(k.c.icon_muted).build(k);
            (title, Button::new(title).leading(loader).state(Enabled::Disabled))
        }
        Offer::Download(newer) => {
            let (title, page) = ("Download Update", newer.page.clone());
            let open = move |host: &mut H, tx: &mut Tx| host.open_link(&page, tx);
            (title, Button::new(title).leading(glyph()).on_press(open))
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
