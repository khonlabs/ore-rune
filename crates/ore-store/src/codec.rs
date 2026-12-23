//! How the domain's values sit in columns. Kinds are stored by a fixed tag rather than by number,
//! so the file reads plainly and a kind added later can't take an old one's place. A tag the code
//! doesn't know is [`Error::Corrupt`], never a guess.

use jiff::Timestamp;
use ore_core::{
    Category, Directory, Discarded, Flags, MailboxRole, Organization, Provider, RemoteMailboxId, Security, Servers,
    SyncScope, Unsubscribe,
};

use crate::Error;

/// An id as SQLite keeps it: a signed 64-bit integer.
pub(crate) fn key(id: u64) -> Result<i64, Error> {
    i64::try_from(id).map_err(|_| Error::Corrupt(format!("id {id} is too large to save")))
}

/// A key read back as an id.
pub(crate) fn id(key: i64) -> Result<u64, Error> {
    u64::try_from(key).map_err(|_| Error::Corrupt(format!("id {key} is negative")))
}

/// A moment as microseconds since the Unix epoch: whole and sortable for every date a message
/// can carry, years -9999 to 9999 included. Mail dates have no finer part to lose.
pub(crate) fn micros(at: Timestamp) -> i64 {
    at.as_microsecond()
}

pub(crate) fn timestamp(micros: i64) -> Result<Timestamp, Error> {
    Timestamp::from_microsecond(micros).map_err(|err| Error::Corrupt(format!("a date out of range: {err}")))
}

/// The number a stamp's Message-ID and boundaries are made from, as 32 hex digits.
pub(crate) fn unique_hex(unique: u128) -> String {
    format!("{unique:032x}")
}

/// The number [`unique_hex`] wrote, read back.
pub(crate) fn unique(hex: &str) -> Result<u128, Error> {
    let read = (hex.len() == 32).then(|| u128::from_str_radix(hex, 16).ok()).flatten();
    read.ok_or_else(|| Error::Corrupt(format!("a message stamp “{hex}”")))
}

/// A message's flags read back, refusing bits no Ore sets.
pub(crate) fn flags(bits: u8) -> Result<Flags, Error> {
    let flags = Flags::from_bits(bits);
    if flags.bits() == bits { Ok(flags) } else { Err(Error::Corrupt(format!("unknown message flags {bits:#b}"))) }
}

/// What a column holds for the whole account's scope.
const ACCOUNT_SCOPE: &str = "account";
/// What a column holding a mailbox's scope starts with, before the server's name for it.
const MAILBOX_SCOPE: &str = "mailbox:";

/// A scope of a server in one column: the whole account, or one of its mailboxes by the
/// server's name for it.
pub(crate) fn scope(scope: &SyncScope) -> String {
    match scope {
        SyncScope::Account => ACCOUNT_SCOPE.to_owned(),
        SyncScope::Mailbox(mailbox) => format!("{MAILBOX_SCOPE}{mailbox}"),
    }
}

/// A scope [`scope`] wrote, read back.
pub(crate) fn scope_of(column: &str) -> Result<SyncScope, Error> {
    if column == ACCOUNT_SCOPE {
        return Ok(SyncScope::Account);
    }
    match column.strip_prefix(MAILBOX_SCOPE) {
        Some(mailbox) => Ok(SyncScope::Mailbox(RemoteMailboxId::new(mailbox))),
        None => Err(Error::Corrupt(format!("an unknown scope “{column}”"))),
    }
}

/// A list of texts in one column: each item ends with a line feed, and a backslash or line feed
/// inside one is escaped, so any list reads back as written, an empty one and one empty item
/// included.
pub(crate) fn list(items: &[String]) -> String {
    let mut out = String::with_capacity(items.iter().map(|item| item.len() + 1).sum());
    for item in items {
        for c in item.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                c => out.push(c),
            }
        }
        out.push('\n');
    }
    out
}

/// A list [`list`] wrote, read back.
pub(crate) fn items(column: &str) -> Result<Vec<String>, Error> {
    let mut items = Vec::new();
    let mut item = String::new();
    let mut chars = column.chars();
    while let Some(c) = chars.next() {
        match c {
            '\n' => items.push(std::mem::take(&mut item)),
            '\\' => match chars.next() {
                Some('\\') => item.push('\\'),
                Some('n') => item.push('\n'),
                _ => return Err(Error::Corrupt("a list with a stray backslash".to_owned())),
            },
            c => item.push(c),
        }
    }
    if item.is_empty() { Ok(items) } else { Err(Error::Corrupt("a list cut short".to_owned())) }
}

/// Which of a message's address fields an `address` row is in. Numbered rather than named: a
/// message has a row for every address it carries, and the numbers are fixed here for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    From = 0,
    To = 1,
    Cc = 2,
    Bcc = 3,
    ReplyTo = 4,
}

impl Field {
    pub(crate) fn code(self) -> i64 {
        self as i64
    }

    pub(crate) fn from_code(code: i64) -> Result<Self, Error> {
        Ok(match code {
            0 => Self::From,
            1 => Self::To,
            2 => Self::Cc,
            3 => Self::Bcc,
            4 => Self::ReplyTo,
            _ => return Err(Error::Corrupt(format!("an unknown address field {code}"))),
        })
    }
}

/// A kind of value tagged in its column, both ways. Each tag is matched in full, so a kind added
/// to the domain doesn't compile until it has one.
pub(crate) trait Tagged: Sized {
    /// What the column holds, for [`Error::Corrupt`] to say.
    const KIND: &'static str;
    fn tag(&self) -> &'static str;
    fn from_tag(tag: &str) -> Option<Self>;
}

/// The value `tag` stands for, or why it can't be read. Tags are the file's own: never what a
/// person is shown, which may change.
pub(crate) fn tagged<T: Tagged>(tag: &str) -> Result<T, Error> {
    T::from_tag(tag).ok_or_else(|| Error::Corrupt(format!("an unknown {} “{tag}”", T::KIND)))
}

/// What an account's `provider` column holds: the kind of provider. What reaching it takes, an
/// IMAP account's servers, is kept in `account_server`. Microsoft accounts kept before Ore told
/// a personal one from a work or school one are all `microsoft`: the directory it then can't know
/// is read as an organization's, as a tenant it doesn't recognise is at sign-in.
pub(crate) fn provider_tag(provider: &Provider) -> &'static str {
    match provider {
        Provider::Demo => "demo",
        Provider::Icloud(_) => "icloud",
        Provider::Imap(_) => "imap",
        Provider::Gmail => "gmail",
        Provider::GmailImap(_) => "gmail-imap",
        Provider::Microsoft(Directory::Organization) => "microsoft",
        Provider::Microsoft(Directory::Personal) => "microsoft-personal",
    }
}

/// The provider `tag` stands for, with the `servers` kept for its account: an account that keeps
/// its mail on IMAP has them, and no other does.
pub(crate) fn provider(tag: &str, servers: Option<Servers>) -> Result<Provider, Error> {
    match (tag, servers) {
        ("demo", None) => Ok(Provider::Demo),
        ("icloud", Some(servers)) => Ok(Provider::Icloud(servers)),
        ("imap", Some(servers)) => Ok(Provider::Imap(servers)),
        ("gmail", None) => Ok(Provider::Gmail),
        ("gmail-imap", Some(servers)) => Ok(Provider::GmailImap(servers)),
        ("microsoft", None) => Ok(Provider::Microsoft(Directory::Organization)),
        ("microsoft-personal", None) => Ok(Provider::Microsoft(Directory::Personal)),
        ("icloud" | "imap" | "gmail-imap", None) => {
            Err(Error::Corrupt(format!("an {tag} account without its servers")))
        }
        ("demo" | "gmail" | "microsoft" | "microsoft-personal", Some(_)) => {
            Err(Error::Corrupt(format!("servers kept for a {tag} account")))
        }
        _ => Err(Error::Corrupt(format!("an unknown provider “{tag}”"))),
    }
}

/// What an `account_server` row's `protocol` holds for an account's IMAP server, and for its SMTP one.
pub(crate) const IMAP: &str = "imap";
pub(crate) const SMTP: &str = "smtp";

impl Tagged for Security {
    const KIND: &'static str = "connection security";

    fn tag(&self) -> &'static str {
        match self {
            Security::Tls => "tls",
            Security::StartTls => "starttls",
        }
    }

    fn from_tag(tag: &str) -> Option<Self> {
        Some(match tag {
            "tls" => Security::Tls,
            "starttls" => Security::StartTls,
            _ => return None,
        })
    }
}

impl Tagged for Organization {
    const KIND: &'static str = "organization";

    fn tag(&self) -> &'static str {
        match self {
            Organization::Folders => "folders",
            Organization::Labels => "labels",
        }
    }

    fn from_tag(tag: &str) -> Option<Self> {
        Some(match tag {
            "folders" => Organization::Folders,
            "labels" => Organization::Labels,
            _ => return None,
        })
    }
}

impl Tagged for MailboxRole {
    const KIND: &'static str = "mailbox role";

    fn tag(&self) -> &'static str {
        match self {
            MailboxRole::Inbox => "inbox",
            MailboxRole::Flagged => "flagged",
            MailboxRole::Important => "important",
            MailboxRole::Drafts => "drafts",
            MailboxRole::Sent => "sent",
            MailboxRole::Archive => "archive",
            MailboxRole::AllMail => "all_mail",
            MailboxRole::Junk => "junk",
            MailboxRole::Trash => "trash",
            MailboxRole::Custom => "custom",
        }
    }

    fn from_tag(tag: &str) -> Option<Self> {
        Some(match tag {
            "inbox" => MailboxRole::Inbox,
            "flagged" => MailboxRole::Flagged,
            "important" => MailboxRole::Important,
            "drafts" => MailboxRole::Drafts,
            "sent" => MailboxRole::Sent,
            "archive" => MailboxRole::Archive,
            "all_mail" => MailboxRole::AllMail,
            "junk" => MailboxRole::Junk,
            "trash" => MailboxRole::Trash,
            "custom" => MailboxRole::Custom,
            _ => return None,
        })
    }
}

impl Tagged for Discarded {
    const KIND: &'static str = "place for mail thrown away";

    fn tag(&self) -> &'static str {
        match self {
            Discarded::Junk => "junk",
            Discarded::Trash => "trash",
        }
    }

    fn from_tag(tag: &str) -> Option<Self> {
        Some(match tag {
            "junk" => Discarded::Junk,
            "trash" => Discarded::Trash,
            _ => return None,
        })
    }
}

impl Tagged for Category {
    const KIND: &'static str = "category";

    fn tag(&self) -> &'static str {
        match self {
            Category::Primary => "primary",
            Category::Promotions => "promotions",
            Category::Social => "social",
            Category::Updates => "updates",
            Category::Forums => "forums",
        }
    }

    fn from_tag(tag: &str) -> Option<Self> {
        Some(match tag {
            "primary" => Category::Primary,
            "promotions" => Category::Promotions,
            "social" => Category::Social,
            "updates" => Category::Updates,
            "forums" => Category::Forums,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests;

/// A body's way to leave its list, as its `unsubscribe_by` and `unsubscribe` columns hold it:
/// the kind of way, and its address.
pub(crate) fn unsubscribe(way: &Unsubscribe) -> (&'static str, &str) {
    let by = match way {
        Unsubscribe::OneClick(_) => "one-click",
        Unsubscribe::Mail(_) => "mail",
        Unsubscribe::Page(_) => "page",
    };
    (by, way.link())
}

/// The way to leave a list that `by` and `link` hold: none where `by` is empty.
pub(crate) fn unsubscribe_of(by: Option<String>, link: Option<String>) -> Result<Option<Unsubscribe>, Error> {
    let (Some(by), Some(link)) = (by, link) else { return Ok(None) };
    match by.as_str() {
        "one-click" => Ok(Some(Unsubscribe::OneClick(link))),
        "mail" => Ok(Some(Unsubscribe::Mail(link))),
        "page" => Ok(Some(Unsubscribe::Page(link))),
        other => Err(Error::Corrupt(format!("an unknown way to unsubscribe “{other}”"))),
    }
}
