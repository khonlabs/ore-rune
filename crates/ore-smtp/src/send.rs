//! Sending one message: its envelope (MAIL, RCPT), then its bytes (DATA). Whatever can be known
//! to fail is checked before a word is said; what the server answers after the whole message went
//! is the one answer whose silence leaves it unknown whether the message is on its way.

use std::io::{self, BufWriter, Read, Write};
use std::iter;
use std::time::Duration;

use ore_net::stream::{MESSAGE_TIMEOUT, Wait};

use crate::reply::{self, Wanted};
use crate::{Client, Error};

const CRLF: &[u8] = b"\r\n";

/// The longest a server takes to answer for a sender or a recipient: it may look each up, or ask
/// another server about them (RFC 5321 §4.5.3.2.2 and §4.5.3.2.3).
const ENVELOPE_TIMEOUT: Duration = Duration::from_secs(300);

impl<S: Read + Write + Wait> Client<S> {
    /// Sends `message`, its RFC 5322 source, from `from` to each of `recipients` (Bcc included),
    /// or to none of them. One that is more than 7-bit text goes only to a server that offers to
    /// take it so ([`takes_eight_bit`](Self::takes_eight_bit)). The connection is ready for the
    /// next message afterwards, unless it broke.
    pub fn send(&mut self, from: &str, recipients: &[String], message: &[u8]) -> Result<(), Error> {
        if recipients.is_empty() {
            return Err(Error::Unsendable("The message has no one to go to.".to_owned()));
        }
        let paths = iter::once(from).chain(recipients.iter().map(String::as_str));
        let mut international = false;
        for path in paths {
            if !goes_in_a_command(path) {
                return Err(Error::Unsendable(format!("“{path}” isn’t an address mail can go to.")));
            }
            if !path.is_ascii() && !self.offers("SMTPUTF8") {
                return Err(Error::Unsendable(format!("The server can’t take mail for addresses like “{path}”.")));
            }
            international |= !path.is_ascii();
        }
        // A server that never said it takes more than 7 bits may cut every letter down to them.
        let eight_bit = !message.is_ascii();
        if eight_bit && !self.takes_eight_bit() {
            return Err(Error::Unsendable("The server only takes mail written in plain ASCII.".to_owned()));
        }
        let size = size_of(message);
        if let Some(limit) = self.size_limit().filter(|&limit| size > limit) {
            return Err(Error::TooLarge { size, limit });
        }

        let mut mail = format!("MAIL FROM:<{from}>");
        if self.offers("SIZE") {
            mail.push_str(&format!(" SIZE={size}"));
        }
        if eight_bit {
            mail.push_str(" BODY=8BITMIME");
        }
        if international {
            mail.push_str(" SMTPUTF8");
        }
        // A connection that won't wait longer waits as long as it did, here and below; one that won't
        // wait as long as it did afterwards breaks on its next command, and says so then.
        self.connection().wait_up_to(Some(ENVELOPE_TIMEOUT)).ok();
        let sent = self.transaction(&mail, recipients, message);
        self.connection().wait_up_to(None).ok();
        if matches!(sent, Err(Error::Refused(_) | Error::RecipientRefused { .. } | Error::TooManyRecipients { .. })) {
            // The server still talks: clear the half-made transaction for the next message.
            self.command("RSET", Wanted::Done).ok();
        }
        sent
    }

    /// Whether the server takes a message that is more than 7-bit text (8BITMIME, RFC 6152).
    pub fn takes_eight_bit(&self) -> bool {
        self.offers("8BITMIME")
    }

    /// The transaction the `mail` command starts.
    fn transaction(&mut self, mail: &str, recipients: &[String], message: &[u8]) -> Result<(), Error> {
        self.command(mail, Wanted::Done)?;
        for (taken, recipient) in recipients.iter().enumerate() {
            match self.command(&format!("RCPT TO:<{recipient}>"), Wanted::Done) {
                Ok(_) => {}
                Err(Error::Refused(reply)) if taken > 0 && reply.is_too_many_recipients() => {
                    return Err(Error::TooManyRecipients { most: taken });
                }
                Err(Error::Refused(reply)) => {
                    return Err(Error::RecipientRefused { recipient: recipient.clone(), reply });
                }
                Err(error) => return Err(error),
            }
        }
        self.command("DATA", Wanted::More)?;
        // Should this break, the message never ended, and the server drops what it had of it.
        write_data(message, self.connection.get_mut()).map_err(reply::broken)?;
        // From here on the message may be on its way: only a no from the server says otherwise.
        self.connection().wait_up_to(Some(MESSAGE_TIMEOUT)).ok();
        match self.expect(Wanted::Done) {
            Ok(_) => Ok(()),
            Err(Error::Closed(why) | Error::Garbled(why)) => Err(Error::Uncertain(why)),
            Err(error) => Err(error),
        }
    }
}

/// Whether `path` can go between `<` and `>` in a command as it is: nothing that would end the
/// line, the brackets or the path early, which would make the rest a command or parameters of
/// the server's.
fn goes_in_a_command(path: &str) -> bool {
    !path.is_empty() && !path.chars().any(|c| c.is_whitespace() || c.is_control() || c == '<' || c == '>')
}

/// The lines of `message`, each without its line break: a CRLF, or an LF alone. A CR alone is part
/// of its line.
fn lines(message: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    message.split_inclusive(|&byte| byte == b'\n').map(|whole| {
        let end = match whole {
            [line @ .., b'\r', b'\n'] | [line @ .., b'\n'] => line.len(),
            line => line.len(),
        };
        whole.split_at(end)
    })
}

/// The size of `message` as SIZE counts it (RFC 1870 §6.1): its lines, each ending in CRLF, without
/// the dots DATA gives some or the line that ends it.
fn size_of(message: &[u8]) -> u64 {
    lines(message).map(|(line, _)| (line.len() + CRLF.len()) as u64).sum()
}

/// Writes `message` to `connection` as DATA sends it: each line ending in CRLF, one that starts with
/// `.` given one more (RFC 5321 §4.5.2), and the `.` line that ends it. What needs neither goes as
/// it is, from where it is: a message may be tens of megabytes.
fn write_data(message: &[u8], connection: &mut impl Write) -> io::Result<()> {
    let mut out = BufWriter::new(connection);
    // From `kept` up to `at`, the message goes as it is.
    let (mut kept, mut at) = (0, 0);
    for (line, end) in lines(message) {
        if line.starts_with(b".") {
            out.write_all(&message[kept..at])?;
            out.write_all(b".")?;
            kept = at;
        }
        at += line.len();
        if end != CRLF {
            out.write_all(&message[kept..at])?;
            out.write_all(CRLF)?;
            kept = at + end.len();
        }
        at += end.len();
    }
    out.write_all(&message[kept..])?;
    out.write_all(b".\r\n")?;
    out.flush()
}

#[cfg(test)]
mod tests;
