//! Real IMAP servers on this computer, which `scripts/mail-servers.sh test` starts and runs these
//! against: what they say is what thousands of servers say, where a server in memory says what we think
//! one does. Every connection is as Ore makes them, over TLS with the certificate checked.

use std::sync::atomic::{AtomicU32, Ordering};

use ore_net::stream::{Secure, connect_secure};

use super::imap::{ImapElsewhere, Reach};
use super::{Weather, ends_in_step};

/// A server on this computer, and whose mail on it.
#[derive(Clone)]
struct Local {
    port: u16,
    username: String,
}

impl Local {
    /// The server on `port`, for an account no other test uses now, emptied of what one before left.
    fn on(port: u16) -> Self {
        static USERS: AtomicU32 = AtomicU32::new(0);
        let user = USERS.fetch_add(1, Ordering::Relaxed) % 99 + 1;
        Self { port, username: format!("user{user}") }
    }
}

impl Reach for Local {
    type Connection = Secure;

    fn connect(&self) -> Secure {
        connect_secure("localhost", self.port).expect("scripts/mail-servers.sh has started it")
    }

    fn username(&self) -> &str {
        &self.username
    }

    fn password(&self) -> &'static str {
        "secret"
    }

    /// Dovecot has another mailbox take its name, the mail moved there: no server lets the Inbox go so, and
    /// Cyrus none it has a use for.
    fn renumbers(&self, mailbox: &str) -> bool {
        let can = self.port == DOVECOT && mailbox != "INBOX";
        if can {
            let commands = [
                "CREATE Rebuilt".to_owned(),
                format!("SELECT {mailbox}"),
                "UID MOVE 1:* Rebuilt".to_owned(),
                "UNSELECT".to_owned(),
                format!("DELETE {mailbox}"),
                format!("RENAME Rebuilt {mailbox}"),
            ];
            self.hears(&commands);
        }
        can
    }
}

const DOVECOT: u16 = 10_993;
const CYRUS: u16 = 11_993;

const STORMY: Weather = Weather { steps: 60, breaks: true, others: true, upheaval: true };

#[test]
#[ignore = "it needs the servers of scripts/mail-servers.sh"]
fn an_account_on_dovecot_ends_in_step() {
    ends_in_step(40, STORMY, || ImapElsewhere::emptied(Local::on(DOVECOT), "Projects"));
}

#[test]
#[ignore = "it needs the servers of scripts/mail-servers.sh"]
fn an_account_on_cyrus_ends_in_step() {
    ends_in_step(40, STORMY, || ImapElsewhere::emptied(Local::on(CYRUS), "INBOX.Projects"));
}
