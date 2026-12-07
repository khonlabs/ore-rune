//! Links the person opens, from a message, an event or Settings: a mail address in a composer of
//! Ore's own, a phone number with the app that makes calls ([`super::phone`]), anything else with
//! the system through Rune, a browser for a web address.

use ore_core::document::{Destination, Href};
use rune::{OpenUrlError, Tx};

use super::App;

impl App {
    /// Opens `href` where it goes. Says so when that fails.
    pub(crate) fn open_link(&mut self, href: &Href, tx: &mut Tx) {
        match href.destination() {
            Destination::Mail if self.write_to(href.as_str()) => return,
            Destination::Phone => return self.call(href),
            Destination::Web | Destination::Mail => {}
        }
        let asked = tx.open_url_then(href.as_str(), |app: &mut App, opened, _| {
            if let Err(err) = opened {
                app.link_failed(err);
            }
        });
        if let Err(err) = asked {
            self.link_failed(err);
        }
    }

    fn link_failed(&mut self, err: OpenUrlError) {
        self.tell(format!("Couldn’t open the link: {}.", unopened(err)));
    }
}

/// Why the system didn't open a page or a link, in the words of a sentence's end.
pub(super) fn unopened(err: OpenUrlError) -> String {
    match err {
        OpenUrlError::Failed(why) => why,
        other => other.to_string(),
    }
}
