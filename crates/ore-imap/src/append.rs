//! Filing a message in a mailbox: a draft, or the copy its sender keeps. It may be tens of
//! megabytes, so one larger than the server takes is turned down before any of it goes, and the
//! server has as long to file it as a mail server has to take one.

use std::io::{Read, Write};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ore_net::stream::{MESSAGE_TIMEOUT, Wait};

use crate::client::Sent;
use crate::command::Command;
use crate::response::{Code, Data};
use crate::{Client, Error};

/// The UID an append gave the message it filed, where the server says (UIDPLUS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appended {
    /// The UIDVALIDITY of the mailbox it went to.
    pub validity: u32,
    pub uid: u32,
}

impl<S: Read + Write + Wait> Client<S> {
    /// Files `message`, its RFC 5322 source, in `mailbox` flagged `flags`, dated `date` when
    /// given (when it was received, as the server sorts by).
    pub fn append(
        &mut self,
        mailbox: &[u8],
        flags: &[&str],
        date: Option<Timestamp>,
        message: &[u8],
    ) -> Result<Option<Appended>, Error> {
        let size = message.len() as u64;
        if let Some(limit) = self.append_limit(mailbox)?.filter(|&limit| size > limit) {
            return Err(Error::MessageTooLarge { size, limit });
        }
        let mut command = Command::new("APPEND").string(mailbox);
        if !flags.is_empty() {
            command = command.arg(&format!("({})", flags.join(" ")));
        }
        if let Some(date) = date {
            command = command.arg(&format!("\"{}\"", internal_date(date)));
        }
        let answer = match self.send(&command.literal(message))? {
            Sent::Whole(underway) => {
                // A connection that won't wait longer waits as long as it did.
                self.connection().wait_up_to(Some(MESSAGE_TIMEOUT)).ok();
                let answer = self.outcome(underway);
                // One that won't wait as long as it did breaks on its next command, and says so then.
                self.connection().wait_up_to(None).ok();
                answer?
            }
            Sent::Answered(answer) => answer,
        };
        Ok(match answer.done.code {
            Some(Code::AppendUid { validity, uid }) => Some(Appended { validity, uid }),
            _ => None,
        })
    }

    /// The largest message `mailbox` takes, in bytes, where the server says (APPENDLIMIT, RFC
    /// 7889): one limit for every mailbox, or, for a server that has one for each, what it says when
    /// asked. One that won't say of this mailbox says why when it is handed a message.
    fn append_limit(&mut self, mailbox: &[u8]) -> Result<Option<u64>, Error> {
        let everywhere = self.capabilities()?.iter().find_map(|offered| {
            let (name, limit) = offered.split_once('=')?;
            limit.parse().ok().filter(|_: &u64| name.eq_ignore_ascii_case("APPENDLIMIT"))
        });
        if everywhere.is_some() || !self.offers("APPENDLIMIT") {
            return Ok(everywhere);
        }
        match self.run(&Command::new("STATUS").string(mailbox).arg("(APPENDLIMIT)")) {
            Ok(answer) => Ok(answer.data.into_iter().find_map(|item| match item {
                Data::Status(status) => status.append_limit,
                _ => None,
            })),
            Err(Error::Refused(_) | Error::Rejected(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

/// `date` as INTERNALDATE writes it: ` 7-Jul-1996 02:44:25 +0000`.
fn internal_date(date: Timestamp) -> String {
    date.to_zoned(TimeZone::UTC).strftime("%e-%b-%Y %H:%M:%S %z").to_string()
}

#[cfg(test)]
mod tests;
