//! Sending one message: its envelope (MAIL, RCPT), then its bytes (DATA). Whatever can be known
//! to fail is checked before a word is said; what the server answers after the whole message went
//! is the one answer whose silence leaves it unknown whether the message is on its way.

use std::io::{Read, Write};
use std::iter;
use std::time::Duration;

use ore_net::stream::Wait;

use crate::{Client, Error, reply};

/// How long a server may take to answer a whole message, which it may check for spam and viruses
/// first (RFC 5321 §4.5.3.2.6).
const DATA_TIMEOUT: Duration = Duration::from_secs(600);

impl<S: Read + Write + Wait> Client<S> {
    /// Sends `message`, its RFC 5322 source, from `from` to each of `recipients` (Bcc included),
    /// or to none of them. The connection is ready for the next message afterwards, unless it
    /// broke.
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
        let (data, size) = dot_stuffed(message);
        if let Some(limit) = self.size_limit().filter(|&limit| size > limit) {
            return Err(Error::TooLarge { size, limit });
        }

        let mut mail = format!("MAIL FROM:<{from}>");
        if self.offers("SIZE") {
            mail.push_str(&format!(" SIZE={size}"));
        }
        if international {
            mail.push_str(" SMTPUTF8");
        }
        self.command(&mail, &[250])?;
        let sent = self.transaction(recipients, &data);
        if matches!(sent, Err(Error::Refused(_) | Error::RecipientRefused { .. } | Error::TooManyRecipients { .. })) {
            // The server still talks: clear the half-made transaction for the next message.
            self.command("RSET", &[250]).ok();
        }
        sent
    }

    /// The rest of a transaction the server took the sender of.
    fn transaction(&mut self, recipients: &[String], data: &[u8]) -> Result<(), Error> {
        for (taken, recipient) in recipients.iter().enumerate() {
            match self.command(&format!("RCPT TO:<{recipient}>"), &[250, 251]) {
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
        self.command("DATA", &[354])?;
        // Should this break, the message never ended, and the server drops what it had of it.
        self.write(data)?;
        // From here on the message may be on its way: only what the server answers says otherwise. A
        // connection that won't wait longer waits as long as it did.
        self.connection().wait_up_to(Some(DATA_TIMEOUT)).ok();
        let answer = reply::read(&mut self.connection);
        // One that won't wait as long as it did breaks on its next command, and says so then.
        self.connection().wait_up_to(None).ok();
        match answer {
            Ok(reply) if reply.code == 250 => Ok(()),
            Ok(reply) => Err(Error::Refused(reply)),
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

/// `message` as DATA sends it: each line ending in CRLF, a line that starts with `.` given one more
/// (RFC 5321 §4.5.2), and the `.` line that ends it. With it, the message's size as SIZE counts it
/// (RFC 1870 §6.1): its lines ending in CRLF, without the dots given or the one that ends it.
fn dot_stuffed(message: &[u8]) -> (Vec<u8>, u64) {
    let mut data = Vec::with_capacity(message.len() + message.len() / 64 + 5);
    let mut dots = 0;
    let mut lines = message.split(|&byte| byte == b'\n').peekable();
    while let Some(line) = lines.next() {
        let last = lines.peek().is_none();
        if last && line.is_empty() {
            break;
        }
        if line.first() == Some(&b'.') {
            data.push(b'.');
            dots += 1;
        }
        data.extend_from_slice(line.strip_suffix(b"\r").unwrap_or(line));
        data.extend_from_slice(b"\r\n");
    }
    let size = (data.len() - dots) as u64;
    data.extend_from_slice(b".\r\n");
    (data, size)
}

#[cfg(test)]
mod tests;
