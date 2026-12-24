//! What writing back starts with: a reply, a reply to everyone and a forward, by the rules mail
//! clients share, each as a [`Prefill`] for a [`Draft`](crate::Draft).

use std::sync::Arc;

use jiff::tz::TimeZone;

use crate::address::written;
use crate::store::same_message_id;
use crate::{
    Account, Address, Discarded, Enclosed, Enclosure, MailStore, Message, Prefill, Timestamp, display_subject,
};

/// How the person writes back to a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Answer {
    /// To whoever the message asks replies to go to.
    Reply,
    /// To them, copying everyone else it went to.
    ReplyAll,
    /// The message itself, to whoever the person chooses.
    Forward,
}

/// What answering `original` starts with, enclosing it as it was written ([`Enclosure`]): `said`,
/// what it says as plain text (its text part, or its HTML's words with their quotes marked), and
/// `html`, its HTML as it goes inside another message, when it has one. Dates read in `zone`.
/// `None` once its account is gone.
///
/// A reply goes where the original asks replies to go, its Reply-To, else to its sender. A reply to
/// mail the person sent themself ([`is_own`]) goes on to whoever that went to instead: those in its
/// To, else those copied, or back to them for a note to themself. Replying to all copies everyone else the original went to, never the person
/// and never anyone twice. A reply goes from the address the original came to, when the account
/// sends from it, and quotes the original under who wrote it and when.
///
/// A forward goes from the account's own address, to no one yet, carrying the original under a
/// block naming who it was from and to, and its files.
pub fn answer(
    store: &MailStore,
    original: &Message,
    said: &str,
    html: Option<&str>,
    answer: Answer,
    zone: &TimeZone,
) -> Option<Prefill> {
    let account = store.account(original.account)?;
    let (mut prefill, kind, head) = match answer {
        Answer::Reply | Answer::ReplyAll => {
            let attribution = format!("On {}, {} wrote:", written_date(original.received, zone), sender(original));
            (reply(store, account, original, answer == Answer::ReplyAll), Enclosed::Quote, attribution)
        }
        Answer::Forward => (forward(account, original), Enclosed::Forward, forwarded_block(original, zone)),
    };
    prefill.enclosure = Some(Enclosure {
        kind,
        head,
        said: normalized(said).trim_end().to_owned(),
        html: html.map(str::to_owned),
        images: Vec::new(),
    });
    Some(prefill)
}

/// Whom a reply to `original` goes to, by the rules [`answer`] goes by: no one when it names no
/// one to answer, or once its account is gone.
pub fn replies_to(store: &MailStore, original: &Message) -> Vec<Address> {
    store.account(original.account).map(|account| reply_recipients(store, account, original)).unwrap_or_default()
}

fn reply_recipients(store: &MailStore, account: &Account, original: &Message) -> Vec<Address> {
    if is_own(store, account, original) {
        let others = |list: &[Address]| distinct(list, |a| account.owns(&a.email), &[]);
        let lists = [others(&original.to), others(&original.cc), distinct(&original.to, |_| false, &[])];
        lists.into_iter().find(|list| !list.is_empty()).unwrap_or_default()
    } else if original.reply_to.is_empty() {
        distinct(std::slice::from_ref(&original.from), |_| false, &[])
    } else {
        distinct(&original.reply_to, |_| false, &[])
    }
}

fn reply(store: &MailStore, account: &Account, original: &Message, all: bool) -> Prefill {
    let to = reply_recipients(store, account, original);
    let recipients: Vec<Address> = original.recipients().cloned().collect();
    let cc = if all { distinct(&recipients, |a| account.owns(&a.email), &to) } else { Vec::new() };
    let from = if is_own(store, account, original) {
        original.from.email.clone()
    } else {
        account.reply_sender(&recipients).email
    };
    let spam = store.discarded(original) == Some(Discarded::Junk);
    Prefill {
        to,
        cc,
        subject: reply_subject(&original.subject),
        account: Some(account.id),
        from: Some(from),
        in_reply_to: original.message_id.as_deref().map(str::to_owned),
        references: references(original, spam),
        ..Prefill::default()
    }
}

/// The block a forward puts its message under: whom it was from and to, when, and its subject.
fn forwarded_block(original: &Message, zone: &TimeZone) -> String {
    let mut block = vec![
        "---------- Forwarded message ----------".to_owned(),
        format!("From: {}", original.from),
        format!("Date: {}", written_date(original.received, zone)),
        format!("Subject: {}", display_subject(&original.subject)),
        format!("To: {}", written(&original.to)),
    ];
    if !original.cc.is_empty() {
        block.push(format!("Cc: {}", written(&original.cc)));
    }
    block.join("\n")
}

fn forward(account: &Account, original: &Message) -> Prefill {
    Prefill {
        subject: forward_subject(&original.subject),
        account: Some(account.id),
        from: Some(account.email.clone()),
        forwards: Some(original.id),
        ..Prefill::default()
    }
}

/// A reply's subject: "Re: " before the original's, unless it already starts with one.
pub fn reply_subject(subject: &str) -> String {
    prefixed(subject, "Re:", &["re:"])
}

/// A forward's subject: "Fwd: " before the original's, unless it already starts with one ("Fwd:"
/// or "Fw:").
pub fn forward_subject(subject: &str) -> String {
    prefixed(subject, "Fwd:", &["fwd:", "fw:"])
}

fn prefixed(subject: &str, prefix: &str, known: &[&str]) -> String {
    let subject = subject.trim();
    let has_one = known.iter().any(|k| subject.get(..k.len()).is_some_and(|start| start.eq_ignore_ascii_case(k)));
    if has_one {
        subject.to_owned()
    } else if subject.is_empty() {
        prefix.to_owned()
    } else {
        format!("{prefix} {subject}")
    }
}

/// The conversation a reply to `original` continues: the original's References (its In-Reply-To
/// when it has none), then the original itself, each once and as it was written. Only the original
/// when it is junk, so a reply doesn't carry on whatever conversation junk claimed to belong to.
pub fn references(original: &Message, spam: bool) -> Vec<String> {
    let before = if spam {
        &[]
    } else if original.references.is_empty() {
        original.in_reply_to.as_slice()
    } else {
        &original.references[..]
    };
    let mut ids: Vec<&Arc<str>> = Vec::new();
    for id in before {
        // The original comes last, whatever it says it follows.
        let named = ids.iter().copied().chain(&original.message_id).any(|named| same_message_id(named, id));
        if !named {
            ids.push(id);
        }
    }
    ids.into_iter().chain(&original.message_id).map(ToString::to_string).collect()
}

/// Whether the person sent `original` themself: from an address of theirs, or, where it lies in
/// Sent, from one they share with others. What it asks of replies says so too: they come back to
/// the person, at an address of theirs or where mail sent from its address asks for them
/// ([`Account::reply_to`]). One asking for them elsewhere only names the person as its sender, as
/// a form on their website does.
fn is_own(store: &MailStore, account: &Account, original: &Message) -> bool {
    let from = &original.from.email;
    let sent = account.owns(from) || (account.can_send_from(from) && store.is_sent(original));
    let asked_for = account.reply_to(from);
    let comes_back = |to: &Address| {
        account.owns(&to.email) || to.is(from) || asked_for.as_ref().is_some_and(|asked| asked.is(&to.email))
    };
    sent && original.reply_to.iter().all(comes_back)
}

/// `addresses` but those `left_out`, those in `already` and any without an address, each once.
fn distinct(addresses: &[Address], left_out: impl Fn(&Address) -> bool, already: &[Address]) -> Vec<Address> {
    let mut kept: Vec<Address> = Vec::new();
    for address in addresses {
        let seen = already.iter().chain(&kept).any(|a| a.is(&address.email));
        if !seen && !address.email.trim().is_empty() && !left_out(address) {
            kept.push(address.clone());
        }
    }
    kept
}

/// Who wrote `original`, as an attribution names them.
fn sender(original: &Message) -> &str {
    let name = original.from.display_name();
    if name.is_empty() { "(No Sender)" } else { name }
}

/// When a message came, as an attribution and a forwarded block give it: "Fri 4 Dec 2026 at 17:00".
fn written_date(at: Timestamp, zone: &TimeZone) -> String {
    at.to_zoned(zone.clone()).strftime("%a %-d %b %Y at %H:%M").to_string()
}

/// `text` quoted under `attribution`, its blank lines at either end left out. Each line goes behind
/// "> ", a line already quoted behind ">" (so "> a" becomes ">> a", as quote levels nest), and a
/// blank one behind ">" alone, so no line ends in a space.
pub(crate) fn quote(text: &str, attribution: &str) -> String {
    let text = normalized(text);
    let mut quoted = attribution.to_owned();
    if text.trim().is_empty() {
        return quoted;
    }
    let lines = text.trim_end().split('\n').map(str::trim_end).skip_while(|line| line.is_empty());
    for line in lines {
        quoted.push('\n');
        quoted.push('>');
        if !line.is_empty() && !line.starts_with('>') {
            quoted.push(' ');
        }
        quoted.push_str(line);
    }
    quoted
}

/// `text` with its lines broken by LF alone.
pub(crate) fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

#[cfg(test)]
mod tests;
