//! What a server says, read into what it means: a command's outcome, the server's go-ahead, and
//! the untagged data that comes with or between them (RFC 3501 §7, with CONDSTORE, UIDPLUS,
//! ENABLE, the response codes of RFC 5530 and what Gmail says of its labels and conversations,
//! X-GM-EXT-1). Data Ore never reads is recognised and passed over ([`Data::Other`]).

use jiff::Timestamp;

use crate::Error;
use crate::parse::Cursor;
use crate::structure::{self, Structure};
use crate::uids::{UidRange, UidSet};

/// One response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Response {
    /// The go-ahead for the rest of a command: a literal's bytes, or AUTHENTICATE's next round.
    /// Its text (base64 during AUTHENTICATE).
    Continue(String),
    /// A command's outcome, under the tag the command was sent with.
    Tagged { tag: String, state: State },
    /// Data that came untagged.
    Untagged(Data),
}

/// A command's outcome, or a word from the server on its own (`* OK`, `* BYE`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub condition: Condition,
    pub code: Option<Code>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    Ok,
    /// Refused: the server won't do it.
    No,
    /// Rejected: the server didn't understand it, or doesn't do it in this state.
    Bad,
    /// The server is closing the connection.
    Bye,
    /// Signed in already, by the connection itself (a greeting only).
    Preauth,
}

/// What a state's `[…]` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Code {
    Alert,
    Capability(Vec<String>),
    PermanentFlags(Vec<String>),
    ReadOnly,
    ReadWrite,
    UidNext(u32),
    UidValidity(u32),
    HighestModSeq(u64),
    NoModSeq,
    AppendUid {
        validity: u32,
        uid: u32,
    },
    /// Where a copy or move filed what it named: the UIDs it was given (`from`) and, in step, the
    /// ones the copies have in the mailbox it filed them in (`to`), whose UIDVALIDITY is `validity`.
    CopyUid {
        validity: u32,
        from: UidSet,
        to: UidSet,
    },
    /// The credentials were wrong (RFC 5530 AUTHENTICATIONFAILED), or right but not allowed in
    /// (AUTHORIZATIONFAILED), or they expired (EXPIRED).
    SignInRefused,
    /// The server can't do it now, but may later (UNAVAILABLE, INUSE, LIMIT).
    Unavailable,
    /// What was named doesn't exist (NONEXISTENT, TRYCREATE).
    NonExistent,
    /// The account is out of space (OVERQUOTA), or, as Gmail says it, of what it lets one ask.
    OverQuota,
    /// The server asks to be asked less (THROTTLED, Gmail's own).
    Throttled,
    /// The server failed at a bug of its own (SERVERBUG).
    ServerBug,
    /// Any other code, its name in capitals.
    Other(String),
}

/// Untagged data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    State(State),
    Capability(Vec<String>),
    Enabled(Vec<String>),
    List(ListItem),
    Flags(Vec<String>),
    Exists(u32),
    Expunge(u32),
    /// The UIDs or message numbers a search found, and the highest mod-sequence among them when
    /// the search asked about one.
    Search {
        numbers: Vec<u32>,
        modseq: Option<u64>,
    },
    Fetch(Fetch),
    Status(Status),
    /// Data Ore doesn't read (RECENT, LSUB, NAMESPACE, ID, …), named.
    Other(String),
}

/// A mailbox a LIST names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    /// Its attributes, `\Noselect` and `\Sent` alike, as written.
    pub attributes: Vec<String>,
    /// What separates the levels of its name; none in a flat namespace.
    pub delimiter: Option<char>,
    /// Its name as the server writes it, which commands give back as it is.
    pub name: Vec<u8>,
}

/// What a mailbox says of itself: any change in it moves one of these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// How many messages it holds.
    pub messages: Option<u32>,
    /// The UID its next message will be given, at least.
    pub uid_next: Option<u32>,
    /// The mod-sequence of its latest change (CONDSTORE).
    pub highest_modseq: Option<u64>,
}

/// What a FETCH said of one message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetch {
    /// Its message number, which changes as messages before it go.
    pub number: u32,
    pub items: Vec<FetchItem>,
}

impl Fetch {
    /// Whether the response holds more of the message than Ore could read
    /// ([`FetchItem::Unreadable`]).
    pub fn is_cut_short(&self) -> bool {
        self.items.contains(&FetchItem::Unreadable)
    }

    pub fn uid(&self) -> Option<u32> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::Uid(uid) => Some(*uid),
            _ => None,
        })
    }

    pub fn flags(&self) -> Option<&[String]> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::Flags(flags) => Some(flags.as_slice()),
            _ => None,
        })
    }

    pub fn internal_date(&self) -> Option<Timestamp> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::InternalDate(date) => Some(*date),
            _ => None,
        })
    }

    pub fn size(&self) -> Option<u64> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::Size(size) => Some(*size),
            _ => None,
        })
    }

    pub fn modseq(&self) -> Option<u64> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::ModSeq(modseq) => Some(*modseq),
            _ => None,
        })
    }

    /// The message's MIME tree, as BODYSTRUCTURE described it.
    pub fn structure(&self) -> Option<&Structure> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::Structure(structure) => Some(structure),
            _ => None,
        })
    }

    /// Gmail's labels on the message (X-GM-LABELS), as Gmail writes them.
    pub fn gmail_labels(&self) -> Option<&[Vec<u8>]> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::GmailLabels(labels) => Some(labels.as_slice()),
            _ => None,
        })
    }

    /// Gmail's id for the conversation the message is in (X-GM-THRID).
    pub fn gmail_thread(&self) -> Option<u64> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::GmailThread(thread) => Some(*thread),
            _ => None,
        })
    }

    /// Gmail's id for the message (X-GM-MSGID).
    pub fn gmail_message(&self) -> Option<u64> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::GmailMessage(message) => Some(*message),
            _ => None,
        })
    }

    /// The bytes of the body section asked as `section` (`HEADER`, `` for the whole message), any
    /// case; none when the server didn't send it or sent NIL.
    pub fn body(&self, section: &str) -> Option<&[u8]> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::Body { section: sent, data: Some(data) } if sent.eq_ignore_ascii_case(section) => {
                Some(data.as_slice())
            }
            _ => None,
        })
    }
}

/// One item of a FETCH.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchItem {
    Uid(u32),
    Flags(Vec<String>),
    InternalDate(Timestamp),
    Size(u64),
    ModSeq(u64),
    /// The message's MIME tree: BODYSTRUCTURE, or BODY without a section, its shorter form.
    Structure(Structure),
    /// A body section: what was asked (`HEADER`, `` for the whole message) and its bytes, none
    /// for NIL.
    Body {
        section: String,
        data: Option<Vec<u8>>,
    },
    /// The labels Gmail files the message under (X-GM-LABELS): its own places as it writes them
    /// (`\Inbox`, `\Important`), the person's by name, as their mailboxes are named.
    GmailLabels(Vec<Vec<u8>>),
    /// Gmail's id for the conversation the message is in (X-GM-THRID).
    GmailThread(u64),
    /// Gmail's id for the message, the same in each of its mailboxes the message shows in
    /// (X-GM-MSGID).
    GmailMessage(u64),
    /// An item Ore didn't ask for, named.
    Other(String),
    /// A MIME tree Ore can't read, the last item of its response: where it ends can't be told, so
    /// what follows it goes unread too. It costs this message alone, not the conversation: the
    /// response was read off the connection whole.
    Unreadable,
}

/// Reads `bytes`, one whole response as the reader read it.
pub fn parse(bytes: &[u8]) -> Result<Response, Error> {
    let mut cursor = Cursor::new(bytes);
    let response = if cursor.eat(b'+') {
        cursor.eat(b' ');
        Response::Continue(cursor.rest())
    } else if cursor.eat(b'*') {
        cursor.space()?;
        Response::Untagged(data(&mut cursor)?)
    } else {
        let tag = cursor.atom()?.to_owned();
        cursor.space()?;
        Response::Tagged { tag, state: state(&mut cursor)? }
    };
    if cursor.at_end() { Ok(response) } else { Err(cursor.garbled("the line’s end")) }
}

fn data(cursor: &mut Cursor<'_>) -> Result<Data, Error> {
    if cursor.peek().is_some_and(|byte| byte.is_ascii_digit()) {
        let number = cursor.number32()?;
        cursor.space()?;
        let kind = cursor.atom()?.to_ascii_uppercase();
        return match kind.as_str() {
            "EXISTS" => Ok(Data::Exists(number)),
            "EXPUNGE" => Ok(Data::Expunge(number)),
            "FETCH" => {
                cursor.space()?;
                Ok(Data::Fetch(Fetch { number, items: fetch_items(cursor)? }))
            }
            _ => {
                cursor.rest();
                Ok(Data::Other(kind))
            }
        };
    }
    let kind = cursor.atom()?.to_ascii_uppercase();
    if let Some(condition) = condition(&kind) {
        return state_after(cursor, condition).map(Data::State);
    }
    match kind.as_str() {
        "CAPABILITY" => Ok(Data::Capability(cursor.atoms_to_end()?)),
        "ENABLED" => Ok(Data::Enabled(cursor.atoms_to_end()?)),
        "FLAGS" => {
            cursor.space()?;
            Ok(Data::Flags(cursor.atom_list()?))
        }
        "LIST" => {
            cursor.space()?;
            list_item(cursor).map(Data::List)
        }
        "SEARCH" => search(cursor),
        "STATUS" => {
            cursor.space()?;
            cursor.astring()?;
            cursor.space()?;
            status(cursor).map(Data::Status)
        }
        _ => {
            cursor.rest();
            Ok(Data::Other(kind))
        }
    }
}

/// `OK`, `NO` or `BAD`, then the text, as a command's outcome.
fn state(cursor: &mut Cursor<'_>) -> Result<State, Error> {
    let word = cursor.atom()?.to_ascii_uppercase();
    match condition(&word) {
        Some(condition @ (Condition::Ok | Condition::No | Condition::Bad)) => state_after(cursor, condition),
        _ => Err(cursor.garbled("OK, NO or BAD")),
    }
}

fn condition(word: &str) -> Option<Condition> {
    Some(match word {
        "OK" => Condition::Ok,
        "NO" => Condition::No,
        "BAD" => Condition::Bad,
        "BYE" => Condition::Bye,
        "PREAUTH" => Condition::Preauth,
        _ => return None,
    })
}

/// A state's code and text, after its condition.
fn state_after(cursor: &mut Cursor<'_>, condition: Condition) -> Result<State, Error> {
    // Some servers end a bare "OK" without the space and text RFC 3501 asks for.
    if !cursor.eat(b' ') {
        return Ok(State { condition, code: None, text: cursor.rest() });
    }
    let code = if cursor.eat(b'[') { Some(code(cursor)?) } else { None };
    if code.is_some() {
        cursor.eat(b' ');
    }
    Ok(State { condition, code, text: cursor.rest().trim().to_owned() })
}

fn code(cursor: &mut Cursor<'_>) -> Result<Code, Error> {
    let name = cursor.atom()?.to_ascii_uppercase();
    let code = match name.as_str() {
        "ALERT" => Code::Alert,
        "CAPABILITY" => Code::Capability(cursor.atoms_to_end()?),
        "PERMANENTFLAGS" => {
            cursor.space()?;
            Code::PermanentFlags(cursor.atom_list()?)
        }
        "READ-ONLY" => Code::ReadOnly,
        "READ-WRITE" => Code::ReadWrite,
        "UIDNEXT" => Code::UidNext(spaced(cursor, Cursor::number32)?),
        "UIDVALIDITY" => Code::UidValidity(spaced(cursor, Cursor::number32)?),
        "HIGHESTMODSEQ" => Code::HighestModSeq(spaced(cursor, Cursor::number)?),
        "NOMODSEQ" => Code::NoModSeq,
        "APPENDUID" => {
            let validity = spaced(cursor, Cursor::number32)?;
            Code::AppendUid { validity, uid: spaced(cursor, Cursor::number32)? }
        }
        "COPYUID" => {
            let validity = spaced(cursor, Cursor::number32)?;
            let from = spaced(cursor, uid_set)?;
            Code::CopyUid { validity, from, to: spaced(cursor, uid_set)? }
        }
        "AUTHENTICATIONFAILED" | "AUTHORIZATIONFAILED" | "EXPIRED" => Code::SignInRefused,
        "UNAVAILABLE" | "INUSE" | "LIMIT" => Code::Unavailable,
        "NONEXISTENT" | "TRYCREATE" => Code::NonExistent,
        "OVERQUOTA" => Code::OverQuota,
        "THROTTLED" => Code::Throttled,
        "SERVERBUG" => Code::ServerBug,
        _ => Code::Other(name),
    };
    // Whatever else the code carries, Ore doesn't read.
    while cursor.peek().is_some_and(|byte| byte != b']' && byte != b'\r' && byte != b'\n') {
        if !cursor.eat(b' ') {
            cursor.skip_value()?;
        }
    }
    cursor.expect(b']')?;
    Ok(code)
}

/// `read` after a space.
fn spaced<'a, T>(cursor: &mut Cursor<'a>, read: fn(&mut Cursor<'a>) -> Result<T, Error>) -> Result<T, Error> {
    cursor.space()?;
    read(cursor)
}

/// A UID set (`4:7,9`).
fn uid_set(cursor: &mut Cursor<'_>) -> Result<UidSet, Error> {
    let mut ranges = Vec::new();
    loop {
        let first = cursor.number32()?;
        let last = if cursor.eat(b':') { cursor.number32()? } else { first };
        ranges.push(UidRange { first, last });
        if !cursor.eat(b',') {
            return Ok(UidSet::of_ranges(ranges));
        }
    }
}

fn list_item(cursor: &mut Cursor<'_>) -> Result<ListItem, Error> {
    let attributes = cursor.atom_list()?;
    cursor.space()?;
    let delimiter = match cursor.nstring()? {
        Some(bytes) => match bytes.as_slice() {
            [byte] if byte.is_ascii() => Some(char::from(*byte)),
            _ => return Err(cursor.garbled("one character between levels")),
        },
        None => None,
    };
    cursor.space()?;
    let name = cursor.astring()?;
    // LIST-EXTENDED may follow with its own data, which Ore doesn't read.
    while cursor.eat(b' ') {
        cursor.skip_value()?;
    }
    Ok(ListItem { attributes, delimiter, name })
}

fn search(cursor: &mut Cursor<'_>) -> Result<Data, Error> {
    let mut numbers = Vec::new();
    let mut modseq = None;
    while cursor.eat(b' ') {
        if cursor.at_end() {
            break;
        }
        if cursor.eat(b'(') {
            if !cursor.eat_word(b"MODSEQ ") {
                return Err(cursor.garbled("MODSEQ"));
            }
            modseq = Some(cursor.number()?);
            cursor.expect(b')')?;
        } else {
            numbers.push(cursor.number32()?);
        }
    }
    Ok(Data::Search { numbers, modseq })
}

/// What a STATUS says of its mailbox, after the mailbox's name.
fn status(cursor: &mut Cursor<'_>) -> Result<Status, Error> {
    cursor.expect(b'(')?;
    let mut status = Status::default();
    while !cursor.eat(b')') {
        let item = cursor.atom()?.to_ascii_uppercase();
        cursor.space()?;
        match item.as_str() {
            "MESSAGES" => status.messages = Some(cursor.number32()?),
            "UIDNEXT" => status.uid_next = Some(cursor.number32()?),
            "HIGHESTMODSEQ" => status.highest_modseq = Some(cursor.number()?),
            _ => cursor.skip_value()?,
        }
        cursor.eat(b' ');
    }
    // Some servers end the line with a space.
    cursor.eat(b' ');
    Ok(status)
}

fn fetch_items(cursor: &mut Cursor<'_>) -> Result<Vec<FetchItem>, Error> {
    cursor.expect(b'(')?;
    let mut items = Vec::new();
    while !cursor.eat(b')') {
        if !items.is_empty() {
            cursor.space()?;
        }
        let item = fetch_item(cursor)?;
        let unreadable = item == FetchItem::Unreadable;
        items.push(item);
        if unreadable {
            cursor.rest();
            break;
        }
    }
    Ok(items)
}

fn fetch_item(cursor: &mut Cursor<'_>) -> Result<FetchItem, Error> {
    let name = cursor.atom()?.to_ascii_uppercase();
    let section = if cursor.eat(b'[') { Some(cursor.section_to_bracket()?.to_owned()) } else { None };
    if section.is_some() && cursor.eat(b'<') {
        cursor.number()?;
        cursor.expect(b'>')?;
    }
    cursor.space()?;
    Ok(match (name.as_str(), section) {
        ("BODY", Some(section)) => FetchItem::Body { section, data: cursor.nstring()? },
        ("UID", None) => FetchItem::Uid(cursor.number32()?),
        ("FLAGS", None) => FetchItem::Flags(cursor.atom_list()?),
        ("RFC822.SIZE", None) => FetchItem::Size(cursor.number()?),
        ("INTERNALDATE", None) => {
            let date = cursor.string()?;
            FetchItem::InternalDate(internal_date(&date).ok_or_else(|| cursor.garbled("a date and time"))?)
        }
        ("BODYSTRUCTURE" | "BODY", None) => {
            structure::structure(cursor).map_or(FetchItem::Unreadable, FetchItem::Structure)
        }
        ("MODSEQ", None) => {
            cursor.expect(b'(')?;
            let modseq = cursor.number()?;
            cursor.expect(b')')?;
            FetchItem::ModSeq(modseq)
        }
        ("X-GM-LABELS", None) => FetchItem::GmailLabels(cursor.astring_list()?),
        ("X-GM-THRID", None) => FetchItem::GmailThread(cursor.number()?),
        ("X-GM-MSGID", None) => FetchItem::GmailMessage(cursor.number()?),
        _ => {
            cursor.skip_value()?;
            FetchItem::Other(name)
        }
    })
}

/// An INTERNALDATE: `17-Jul-1996 02:44:25 -0700`, its day maybe padded with a space.
fn internal_date(bytes: &[u8]) -> Option<Timestamp> {
    let text = std::str::from_utf8(bytes).ok()?.trim();
    jiff::fmt::strtime::parse("%d-%b-%Y %H:%M:%S %z", text).ok()?.to_timestamp().ok()
}

#[cfg(test)]
mod tests;
