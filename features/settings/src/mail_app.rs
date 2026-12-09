//! Settings › General › Default mail app: which app the system opens email links (`mailto:`)
//! with, and the button that asks it to make that Ore. The system holds the answer, and it can
//! change behind Ore's back (another mail app's settings can claim the links), so it is looked up
//! again each time the row comes into sight and each time Ore comes back to the front, and never
//! kept from one launch to the next.
//!
//! [`MailApp`] is the record of what the host looked up and asked; its [`step`](MailApp::step)
//! answers each [`Event`] with the [`Effect`] the host carries out.

use ore_ui::icons;
use rune::{El, UrlSchemeError, icon, text};
use rune_kit::{Button, Kit, State};

use crate::SettingsHost;
use ore_ui::settings::setting_with_detail;

/// The app the system opens email links with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Handler {
    /// This copy of Ore.
    Ore,
    /// Another app, by the name the system shows for it.
    Other(String),
    /// None at all.
    Nothing,
}

/// Whether the answer in hand is the latest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lookup {
    /// It may not be: the row has been out of sight, or Ore away from the front, since it came.
    Stale,
    /// A lookup is on its way.
    Pending,
    /// Nothing has happened since that could change it.
    Current,
}

/// Where Ore's asking to open email links stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asking {
    /// Not asking.
    Idle,
    /// The system is asked and, on a Mac, may be asking the person to confirm.
    Waiting,
    /// The system refused or failed, saying why in its own words: told until the system's answer
    /// changes, when it is old news.
    Failed(String),
    /// This copy of Ore can't ask, and why: on a Mac, one that isn't running from its app bundle,
    /// or a macOS before 12.
    Unable(String),
}

/// What Ore knows of which app opens email links, and of its own asking to be the one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailApp {
    /// The last answer, shown until the next comes: `None` before the first.
    handler: Option<Handler>,
    lookup: Lookup,
    asking: Asking,
}

impl Default for MailApp {
    fn default() -> Self {
        Self { handler: None, lookup: Lookup::Stale, asking: Asking::Idle }
    }
}

/// What happens to the row, or comes back from the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Whether the row is in sight: each frame, as the host sees it.
    Seen(bool),
    /// Ore came back to the front, from where the person may have picked another app.
    Returned,
    /// The system's answer to a lookup.
    Found(Handler),
    /// The person asks for Ore to open email links.
    Ask,
    /// The system's answer to that.
    Answered(Result<(), UrlSchemeError>),
}

/// What the host does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Effect {
    None,
    /// Look up which app opens email links, off the UI thread, and answer [`Event::Found`].
    LookUp,
    /// Ask the system to make Ore the app that opens them, and answer [`Event::Answered`].
    Claim,
}

impl MailApp {
    /// The app that opens email links, as last looked up.
    pub fn handler(&self) -> Option<&Handler> {
        self.handler.as_ref()
    }

    pub fn asking(&self) -> &Asking {
        &self.asking
    }

    /// Takes in `event`, saying what the host does about it.
    pub fn step(&mut self, event: Event) -> Effect {
        match event {
            Event::Seen(true) if self.lookup == Lookup::Stale => {
                self.lookup = Lookup::Pending;
                Effect::LookUp
            }
            Event::Seen(true) => Effect::None,
            // Out of sight, the answer can change unseen; one on its way may already have.
            Event::Seen(false) | Event::Returned => {
                self.lookup = Lookup::Stale;
                Effect::None
            }
            Event::Found(handler) => {
                // Another app named since: the person, or another app's settings, picked meanwhile.
                if matches!(self.asking, Asking::Failed(_)) && self.handler.as_ref() != Some(&handler) {
                    self.asking = Asking::Idle;
                }
                self.handler = Some(handler);
                if self.lookup == Lookup::Pending {
                    self.lookup = Lookup::Current;
                }
                Effect::None
            }
            Event::Ask => self.ask(),
            Event::Answered(answer) => {
                self.answered(answer);
                Effect::None
            }
        }
    }

    fn ask(&mut self) -> Effect {
        let free = matches!(self.asking, Asking::Idle | Asking::Failed(_));
        if !free || self.handler == Some(Handler::Ore) {
            return Effect::None;
        }
        self.asking = Asking::Waiting;
        Effect::Claim
    }

    fn answered(&mut self, answer: Result<(), UrlSchemeError>) {
        if self.asking != Asking::Waiting {
            return;
        }
        self.asking = match answer {
            Ok(()) => Asking::Idle,
            Err(UrlSchemeError::Unsupported(why)) => Asking::Unable(why),
            Err(UrlSchemeError::Failed(why)) => Asking::Failed(why),
            Err(invalid @ UrlSchemeError::Invalid) => Asking::Failed(invalid.to_string()),
        };
        // The person may have turned the system down, or the system picked otherwise: what
        // changed is read back rather than assumed.
        self.lookup = Lookup::Stale;
    }
}

/// The row: which app opens email links, and the button that makes it Ore, or a check once it is,
/// however it came to be: a copy that can't ask has nothing left to ask for then.
pub(crate) fn view<H: SettingsHost>(mail_app: &MailApp, k: &Kit) -> El {
    let (words, warns) = match (&mail_app.asking, &mail_app.handler) {
        (Asking::Waiting, _) => ("Waiting for the system to make Ore the default…".to_owned(), false),
        (_, Some(Handler::Ore)) => ("Email links open in Ore.".to_owned(), false),
        (Asking::Unable(why), _) => (format!("Ore can’t make itself the default here: {why}."), true),
        (Asking::Failed(why), _) => (format!("Couldn’t make Ore the default mail app: {why}"), true),
        (Asking::Idle, Some(Handler::Other(name))) => (format!("Email links open in {name}."), false),
        (Asking::Idle, Some(Handler::Nothing)) => ("No app is set to open email links.".to_owned(), false),
        (Asking::Idle, None) => ("Looking up which app opens email links…".to_owned(), false),
    };
    let detail = text(words)
        .font(k.ty.caption())
        .color(if warns { k.c.warning.fg } else { k.c.text_muted })
        .wrap()
        .key("settings-mail-app-detail");
    let control = match (&mail_app.asking, &mail_app.handler) {
        (_, None) => None,
        (_, Some(Handler::Ore)) => Some(
            icon(&icons::DONE, 16.0)
                .color(k.c.icon_accent)
                .label("Ore is the default mail app")
                .key("settings-mail-app-done"),
        ),
        (Asking::Unable(_), _) => None,
        (asking, _) => {
            let mut button = Button::new("Make Ore Default").on_press(|host: &mut H| host.make_default_mail_app());
            if *asking == Asking::Waiting {
                button = button.state(State::Disabled);
            }
            Some(button.build(k).key("settings-mail-app-make-default"))
        }
    };
    setting_with_detail(k, "Default mail app", detail, control)
}

#[cfg(test)]
mod tests;
