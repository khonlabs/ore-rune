//! iCloud's server, as people report it to differ from what RFC 3501 has a client expect; none of it was
//! tried against iCloud itself. It has no MOVE and
//! marks no mailbox for its use. It says VANISHED of mail that goes, where no client enabled QRESYNC. A
//! search of its that finds nothing goes unanswered but for its outcome, and one that finds something finds
//! mail deleted a while ago with it, of which a FETCH says nothing. It describes a message's structure
//! [loosely](super::structure::loosely).

use super::{CAPABILITIES, Mailbox, TestServer};

/// What it offers of what others do.
const LEFT_OUT: [&str; 3] = ["MOVE", "SPECIAL-USE", "LIST-EXTENDED"];

impl TestServer {
    /// iCloud's server, with its own mailboxes and nothing in them.
    pub(crate) fn icloud() -> Self {
        let mut capabilities = CAPABILITIES.to_vec();
        capabilities.retain(|offered| !LEFT_OUT.contains(offered));
        capabilities.extend(["XAPPLELITERAL", "LIST-STATUS", "QRESYNC", "ENABLE"]);
        let names = ["INBOX", "Sent Messages", "Drafts", "Archive", "Junk", "Deleted Messages"];
        let mailboxes = names.iter().zip(101..).map(|(name, validity)| {
            let mailbox = Mailbox::new(name, vec!["\\HasNoChildren"], validity, None);
            Mailbox { still_found: Some(Vec::new()), ..mailbox }
        });
        let server = Self::with(capabilities, mailboxes.collect());
        server.lock().is_icloud = true;
        server
    }
}
