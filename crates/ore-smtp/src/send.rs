//! Sending one message: its envelope (MAIL, RCPT), then its bytes (DATA). Whatever can be known
//! to fail is checked before a word is said. The line that ends the message is the server's to act
//! on, so it goes apart from the rest: until it is said, whatever breaks, the message certainly
//! didn't go; from then on only what the server answers tells.

use std::io::{self, BufWriter, Read, Write};
use std::iter;
use std::time::Duration;

use ore_net::stream::{MESSAGE_TIMEOUT, Wait};

use crate::client::not_hoped;
use crate::reply::{self, Kind};
use crate::{Client, Error, RefusedRecipient};

const CRLF: &[u8] = b"\r\n";

/// The line that ends a message.
const END: &[u8] = b".\r\n";

/// How many commands go at once to a server that takes them so (PIPELINING, RFC 2920): few enough for
/// their replies to wait unread while the rest of them goes, so neither side waits for the other.
const PIPELINED: usize = 50;

/// The longest a server takes to answer for the sender, each recipient, and whether it is ready for
/// the message: it may look each up with a server of someone else's first (RFC 5321 §4.5.3.2).
const ENVELOPE_TIMEOUT: Duration = Duration::from_secs(300);

impl<S: Read + Write + Wait> Client<S> {
    /// Sends `message`, its RFC 5322 source, from `from` to each of `recipients` (Bcc included),
    /// or to none of them. One that is more than 7-bit text goes only to a server that offers to
    /// take it so ([`takes_eight_bit`](Self::takes_eight_bit)).
    ///
    /// It ends the conversation: a connection carries one message, so none is ever said into what
    /// is left of another.
    pub fn send(mut self, from: &str, recipients: &[String], message: &[u8]) -> Result<(), Error> {
        let mail = self.mail_command(from, recipients, message);
        match mail.and_then(|mail| self.envelope(&mail, recipients)) {
            Ok(()) => self.message(message),
            // Out of step with the server, it is let go without a word more.
            Err(error @ (Error::Closed(_) | Error::Garbled(_))) => Err(error),
            Err(error) => {
                self.quit();
                Err(error)
            }
        }
    }

    /// Whether the server takes a message that is more than 7-bit text (8BITMIME, RFC 6152).
    pub fn takes_eight_bit(&self) -> bool {
        self.offers("8BITMIME")
    }

    /// The command that starts sending `message`, or why the server could never take it.
    fn mail_command(&self, from: &str, recipients: &[String], message: &[u8]) -> Result<String, Error> {
        if recipients.is_empty() {
            return Err(Error::Unsendable("The message has no one to go to.".to_owned()));
        }
        let takes_any_letter = self.offers("SMTPUTF8");
        let mut international = false;
        for path in iter::once(from).chain(recipients.iter().map(String::as_str)) {
            if !goes_in_a_command(path) {
                return Err(Error::Unsendable(format!("“{path}” isn’t an address mail can go to.")));
            }
            if !path.is_ascii() && !takes_any_letter {
                return Err(Error::Unsendable(format!("The server can’t take mail for addresses like “{path}”.")));
            }
            international |= !path.is_ascii();
        }
        // An address it doesn't go to may be beyond ASCII too, as the one to answer it at.
        let mut header = lines(message).map(|(line, _)| line).take_while(|line| !line.is_empty());
        if !header.all(<[u8]>::is_ascii) {
            if !takes_any_letter {
                let why = "The message names an address in letters the server can’t take.";
                return Err(Error::Unsendable(why.to_owned()));
            }
            international = true;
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
        Ok(mail)
    }

    /// Says who the message is from, with `mail`, and each it goes to, until the server is ready for
    /// it: many at once where it takes them so. Every recipient is asked about, for the person to hear
    /// of all it won't take at once.
    fn envelope(&mut self, mail: &str, recipients: &[String]) -> Result<(), Error> {
        self.waiting(ENVELOPE_TIMEOUT);
        let at_once = if self.offers("PIPELINING") { PIPELINED } else { 1 };
        let ask = |recipient| format!("RCPT TO:<{recipient}>\r\n");
        let commands: Vec<String> = iter::once(format!("{mail}\r\n")).chain(recipients.iter().map(ask)).collect();
        // Who each reply is about: the sender, then each recipient.
        let mut about = iter::once(None).chain(recipients.iter().map(Some));
        let (mut taken, mut refused, mut failed) = (0, Vec::new(), None);
        for group in commands.chunks(at_once) {
            self.say(&group.concat())?;
            // The replies to all that was said are read whatever the first of them are, so that the
            // conversation stays in step.
            for about in about.by_ref().take(group.len()) {
                let answer = self.expect(Kind::Done);
                let broke = matches!(answer, Err(Error::Closed(_) | Error::Garbled(_)));
                match (answer, about) {
                    // What it says after that answers nothing but that.
                    _ if failed.is_some() => {}
                    (Ok(_), None) => {}
                    (Ok(_), Some(_)) => taken += 1,
                    (Err(Error::Refused(reply)), Some(_)) if taken > 0 && reply.is_too_many_recipients() => {
                        failed = Some(Error::TooManyRecipients { most: taken });
                    }
                    (Err(Error::Refused(reply)), Some(address)) if !reply.is_about_the_connection() => {
                        refused.push(RefusedRecipient { address: address.clone(), reply });
                    }
                    (Err(error), _) => failed = Some(error),
                }
                if broke {
                    break;
                }
            }
            if failed.is_some() {
                break;
            }
        }
        // Some servers hang up on whoever names a few they won't take: those are why.
        if !refused.is_empty() {
            return Err(Error::RecipientsRefused(refused));
        }
        failed.map_or(Ok(()), Err)?;
        // Asked for once everyone was taken, and never along with them: a server that says "go on" has
        // to be given a message, which goes to whoever it did take.
        self.command("DATA", Kind::GoOn)?;
        self.expect_nothing()
    }

    /// Hands over `message`, which the server is ready for.
    fn message(mut self, message: &[u8]) -> Result<(), Error> {
        // Should this break, the connection goes with it: the message never ended, and the server
        // drops what it had of it (RFC 5321 §4.1.1.10).
        if let Err(error) = write_content(message, self.connection.get_mut()) {
            return Err(self.last_words(error));
        }
        // From here on the message may be on its way, even where the line that ends it couldn't be
        // written whole: only what the server answers says otherwise.
        self.waiting(MESSAGE_TIMEOUT);
        self.write(END).ok();
        let answer = reply::read(&mut self.connection).map_err(|error| Error::Uncertain(error.to_string()))?;
        self.quit();
        match answer.kind() {
            Kind::Done => Ok(()),
            Kind::NotNow | Kind::Never => Err(Error::Refused(answer)),
            Kind::GoOn => Err(Error::Uncertain(not_hoped(answer).to_string())),
        }
    }

    /// Waits up to `limit` for each answer from now on. A connection that won't waits as long as it
    /// did.
    fn waiting(&self, limit: Duration) {
        self.connection().wait_up_to(Some(limit)).ok();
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

/// Writes `message` to `connection` as DATA sends it, but for the line that ends it: each line ending
/// in CRLF, and one that starts with `.` given one more (RFC 5321 §4.5.2). What needs neither goes
/// as it is, from where it is: a message may be tens of megabytes.
fn write_content(message: &[u8], connection: &mut impl Write) -> io::Result<()> {
    let mut out = BufWriter::new(connection);
    let written = write_stuffed(message, &mut out).and_then(|()| out.flush());
    // Dropped, it would try once more to write what it couldn't.
    drop(out.into_parts());
    written
}

fn write_stuffed(message: &[u8], out: &mut impl Write) -> io::Result<()> {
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
    out.write_all(&message[kept..])
}

#[cfg(test)]
mod tests;
