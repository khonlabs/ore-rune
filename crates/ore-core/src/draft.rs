//! A message being written: what the person typed, as they typed it, until it is sent or thrown
//! away.

use std::borrow::Cow;

use unicode_segmentation::UnicodeSegmentation;

use crate::address::written;
use crate::compose::normalized;
use crate::formatting::Formatting;
use crate::{
    Account, AccountId, Address, DraftId, Enclosure, InlineImage, Message, OutgoingAttachment, OutgoingMessage,
    Prefill, Typed, is_envelope_path, parse_typed, single_line,
};

mod doubt;
mod left_out;
mod pictures;

pub use doubt::Doubt;
pub use left_out::{LeftOut, Missing};
pub use pictures::picture_label;

/// Most characters of a draft's text a list row shows under its subject.
const PREVIEW_LEN: usize = 200;

/// A message being written. Its address fields hold what the person typed, unread until it is
/// sent, so whatever they typed is kept as they left it, an unfinished address included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub id: DraftId,
    pub account: AccountId,
    /// The address it goes from: the account's own, or one of its aliases. One the account doesn't
    /// send from, removed since or not listed yet, stays what the person chose, and nothing goes from
    /// it ([`Unsendable::NotFrom`]).
    pub from: String,
    /// Addresses as typed, separated by commas.
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    /// What the person writes, as they see and edit it: their own text, then their signature. Lines
    /// are broken by LF. A draft taken up from elsewhere, or kept by an earlier Ore, holds what it
    /// quotes here too, after the signature.
    pub text: String,
    /// How the person formatted `text`, beside it: what the message's HTML draws of it.
    pub formatting: Formatting,
    /// The pictures set in `text` ([`Mark::Picture`](crate::formatting::Mark::Picture)), by
    /// Content-ID; one no longer set there goes nowhere.
    pub pictures: Vec<InlineImage>,
    pub files: Vec<OutgoingAttachment>,
    /// The message it answers, without angle brackets.
    pub in_reply_to: Option<String>,
    /// The conversation it continues, oldest first, without angle brackets.
    pub references: Vec<String>,
    /// Where Ore put the account's signature, so it follows a change of account while the person
    /// leaves it as it was; `None` in a draft Ore didn't start, taken up from elsewhere.
    pub signature: Option<Signature>,
    /// The message it answers as it was written, below the person's text and apart from it: a
    /// reply's quote, or the message a forward carries.
    pub enclosure: Option<Enclosure>,
    /// What it goes without that it was to have.
    pub left_out: LeftOut,
    /// The Message-IDs it may have gone under already: one for each time it was sent, its server never said
    /// what became of it, and the person took it out of the outbox to change ([`MailStore::withdraw`]).
    ///
    /// [`MailStore::withdraw`]: crate::MailStore::withdraw
    pub maybe_sent_as: Vec<String>,
}

/// Why a draft can't be sent as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unsendable {
    /// Its account doesn't send from this address, the one it goes from: an alias removed since it
    /// was written, or not listed yet. It never goes from another than the one the person chose.
    NotFrom(String),
    /// It goes to no one.
    NoRecipients,
    /// What To, Cc or Bcc hold that names no address a server would take, entry by entry: a
    /// name alone, or an address missing part of itself.
    Unreadable(Vec<String>),
}

/// The signature Ore placed in a draft's text, where it placed it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signature {
    /// The signature as placed, with the lines that set it apart from the person's text; empty
    /// while the account has none.
    pub block: String,
    /// How many bytes of the text follow it: none in a draft Ore starts, as what it answers is
    /// enclosed apart; the quote a draft kept by an earlier Ore holds in its text.
    pub after: usize,
}

/// What a draft written elsewhere says, as Ore goes on with it: read from how it was written there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TakenUp {
    /// What the person wrote, lines broken by LF, how they formatted it and the pictures they set in it,
    /// as [`Draft`] keeps them.
    pub text: String,
    pub formatting: Formatting,
    pub pictures: Vec<InlineImage>,
    /// The conversation it goes on from, where the program it was written in set it apart.
    pub enclosure: Option<Enclosure>,
    /// Whether it was written with what a message Ore writes has none of, such as a table or text of
    /// another size: once it goes on here, that is gone.
    pub is_reduced: bool,
}

impl Draft {
    /// A draft starting with `prefill`, from `account`: from the address the prefill asks for when
    /// the account sends from it, else from the one its new mail goes from. The account's signature
    /// goes under the person's text: at the end of a new message, set apart by "-- " as signatures
    /// are, or above the quote or the forwarded message, without the "-- " that would make what
    /// follows read as part of it.
    pub fn start(id: DraftId, prefill: &Prefill, account: &Account) -> Self {
        let block = signature_block(&account.signature, prefill.enclosure.is_some());
        let asked_for = prefill.from.as_deref().map(str::trim).filter(|email| account.can_send_from(email));
        Self {
            id,
            account: account.id,
            from: asked_for.map_or_else(|| account.default_sender().email, str::to_owned),
            to: written(&prefill.to),
            cc: written(&prefill.cc),
            bcc: written(&prefill.bcc),
            subject: single_line(&prefill.subject).trim().to_owned(),
            text: format!("{}{block}", normalized(&prefill.body)),
            formatting: Formatting::default(),
            pictures: Vec::new(),
            files: Vec::new(),
            in_reply_to: prefill.in_reply_to.clone(),
            references: prefill.references.clone(),
            signature: Some(Signature { block, after: 0 }),
            enclosure: prefill.enclosure.clone(),
            left_out: LeftOut::default(),
            maybe_sent_as: Vec::new(),
        }
    }

    /// Draft `id`, going on with `message`, a draft written elsewhere, from `account`: addressed as
    /// it was filed, from the address it was written from even where the account doesn't send from
    /// that, saying `said`, as read from its body, and carrying `files`. The account's signature where Ore
    /// places it, as another of the person's devices did, say, is the one it placed: it follows a change
    /// of account. Any other end of the text is the person's.
    pub fn take_up(
        id: DraftId,
        message: &Message,
        account: &Account,
        said: TakenUp,
        files: Vec<OutgoingAttachment>,
    ) -> Self {
        let from = message.from.email.trim();
        let TakenUp { text, formatting, pictures, enclosure, is_reduced: _ } = said;
        let block = signature_block(&account.signature, enclosure.is_some());
        let is_signed = !block.is_empty() && text.ends_with(&block);
        Self {
            id,
            account: account.id,
            from: if from.is_empty() { account.default_sender().email } else { from.to_owned() },
            to: written(&message.to),
            cc: written(&message.cc),
            bcc: written(&message.bcc),
            subject: single_line(&message.subject).trim().to_owned(),
            text,
            formatting,
            pictures,
            files,
            in_reply_to: message.in_reply_to.as_deref().map(str::to_owned),
            references: message.references.iter().map(ToString::to_string).collect(),
            signature: is_signed.then_some(Signature { block, after: 0 }),
            enclosure,
            left_out: LeftOut::default(),
            maybe_sent_as: Vec::new(),
        }
    }

    /// Where the person's own text ends: ahead of the signature Ore placed, or the whole text once
    /// they have changed it. The caret starts here.
    pub fn own_text_end(&self) -> usize {
        self.signature_at().unwrap_or(self.text.len())
    }

    /// Where the person's own text is, while Ore can tell: ahead of the signature it placed, as it
    /// placed it. `None` in a draft taken up from elsewhere, or once the person changed the
    /// signature, where their text and what follows run together.
    pub fn own_range(&self) -> Option<std::ops::Range<usize>> {
        self.signature_at().map(|at| 0..at)
    }

    /// What it answers, as plain text: the conversation a reply quotes, or the message a forward
    /// carries. In a draft kept by an earlier Ore, what follows the signature Ore placed. Empty
    /// in a new message, and where Ore can't tell it from the person's text ([`Draft::own_range`]).
    pub fn quoted(&self) -> Cow<'_, str> {
        if let Some(enclosure) = &self.enclosure {
            return Cow::Owned(enclosure.text());
        }
        match self.placed_signature() {
            Some((at, signature)) => Cow::Borrowed(self.text[at + signature.block.len()..].trim_start()),
            None => Cow::Borrowed(""),
        }
    }

    /// What it says as plain text: the person's text, then what it encloses a blank line below,
    /// as the copy filed in Drafts reads.
    pub fn plain(&self) -> String {
        let text = self.text.clone();
        let (formatting, enclosure) = (self.formatting.clone(), self.enclosure.clone());
        OutgoingMessage { text, formatting, enclosure, ..OutgoingMessage::default() }.plain()
    }

    /// Whether Ore placed a signature to follow the person's text.
    pub fn signs(&self) -> bool {
        self.signature.as_ref().is_some_and(|signature| !signature.block.is_empty())
    }

    /// Whether there is anything to keep: a recipient, a subject, a file, or text besides the
    /// signature as Ore placed it. A signature alone is no message.
    pub fn has_content(&self) -> bool {
        let typed = [&self.to, &self.cc, &self.bcc, &self.subject].into_iter().any(|field| !field.trim().is_empty());
        typed || self.enclosure.is_some() || !self.files.is_empty() || self.says_anything()
    }

    /// Whether the person said anything in it themselves: text besides the signature as Ore placed
    /// it. A picture set among the words says something by the text it stands over; one taken out
    /// again, kept for undoing that, says nothing. An answer starts with who it goes to and what it
    /// quotes filled in, and says nothing until the person writes. Its files may be theirs or the
    /// ones a forward carries, which only whoever started it knows.
    pub fn says_anything(&self) -> bool {
        let text = match self.placed_signature() {
            Some((at, signature)) => [&self.text[..at], &self.text[at + signature.block.len()..]].concat(),
            None => self.text.clone(),
        };
        !text.trim().is_empty()
    }

    /// Answers as `answer` does instead, the person switching a reply to one to everyone, say, or
    /// to a forward: who it goes to, the address of its account it goes from, its subject, the
    /// conversation it continues and what it encloses come from that, whole. What they wrote and whom they
    /// put in Bcc stay.
    pub fn answer_as(&mut self, answer: &Prefill) {
        if let Some(from) = answer.from.as_ref().filter(|_| answer.account == Some(self.account)) {
            self.from.clone_from(from);
        }
        self.to = written(&answer.to);
        self.cc = written(&answer.cc);
        self.subject = single_line(&answer.subject).trim().to_owned();
        self.in_reply_to.clone_from(&answer.in_reply_to);
        self.references.clone_from(&answer.references);
        self.enclosure.clone_from(&answer.enclosure);
        self.left_out = LeftOut::default();
    }

    /// Sends it from `email` of `account`, or from the address its new mail goes from when the account
    /// doesn't send from that. Moving to another account swaps in its signature, unless the person
    /// changed the one Ore placed.
    pub fn send_from(&mut self, account: &Account, email: &str) {
        if account.id != self.account {
            if let Some((at, Signature { block: placed, after })) =
                self.placed_signature().map(|(at, s)| (at, s.clone()))
            {
                let block = signature_block(&account.signature, after > 0 || self.enclosure.is_some());
                self.formatting.replace(&self.text, at..at + placed.len(), &block);
                self.text.replace_range(at..at + placed.len(), &block);
                self.signature = Some(Signature { block, after });
            }
            self.account = account.id;
        }
        let email = email.trim();
        self.from = if account.can_send_from(email) { email.to_owned() } else { account.default_sender().email };
    }

    /// The addresses typed in `field` (its To, Cc or Bcc), leaving out what names none: who the
    /// copy filed in Drafts shows it going to.
    pub fn addresses(field: &str) -> Vec<Address> {
        parse_typed(field).into_iter().filter_map(Typed::address).collect()
    }

    /// The person's own text on one line, as a list row shows it under the subject.
    pub fn preview(&self) -> String {
        let own = self.text[..self.own_text_end()].split_whitespace().collect::<Vec<_>>().join(" ");
        own.graphemes(true).take(PREVIEW_LEN).collect()
    }

    /// The message to send from `account`, its address fields read: from the address it goes from,
    /// under the name that address goes out with and with its Reply-To. Refused when the account
    /// sends from that address no more, while a field holds what names no address, or when it goes
    /// to no one.
    pub fn outgoing(&self, account: &Account) -> Result<OutgoingMessage, Unsendable> {
        if !account.can_send_from(&self.from) {
            return Err(Unsendable::NotFrom(self.from.clone()));
        }
        let mut unreadable = Vec::new();
        let mut read = |field: &str| -> Vec<Address> {
            let mut addresses = Vec::new();
            for entry in parse_typed(field) {
                match entry {
                    Typed::Address(address) if is_envelope_path(&address.email) => addresses.push(address),
                    Typed::Address(address) => unreadable.push(address.to_string()),
                    Typed::Unreadable(text) => unreadable.push(text),
                }
            }
            addresses
        };
        let (to, cc, bcc) = (read(&self.to), read(&self.cc), read(&self.bcc));
        if !unreadable.is_empty() {
            return Err(Unsendable::Unreadable(unreadable));
        }
        if to.is_empty() && cc.is_empty() && bcc.is_empty() {
            return Err(Unsendable::NoRecipients);
        }
        Ok(OutgoingMessage { to, cc, bcc, ..self.filed(account) })
    }

    /// The copy filed in Drafts as it now stands, from `account`: as [`outgoing`](Self::outgoing),
    /// but for a draft as it is, unfinished, addressed to what its fields name so far.
    pub fn filed(&self, account: &Account) -> OutgoingMessage {
        let from = account.sender(&self.from);
        OutgoingMessage {
            draft: Some(self.id.clone()),
            reply_to: account.reply_to(&from.email).into_iter().collect(),
            from,
            to: Self::addresses(&self.to),
            cc: Self::addresses(&self.cc),
            bcc: Self::addresses(&self.bcc),
            subject: self.subject.clone(),
            text: self.text.clone(),
            formatting: self.formatting.clone(),
            pictures: self.pictures.clone(),
            html: None,
            enclosure: self.enclosure.clone(),
            in_reply_to: self.in_reply_to.clone(),
            references: self.references.clone(),
            attachments: self.files.clone(),
        }
    }

    /// Where the signature Ore placed starts, while it is there as placed.
    fn signature_at(&self) -> Option<usize> {
        self.placed_signature().map(|(at, _)| at)
    }

    /// The signature Ore placed and where it starts, while it is there as placed.
    fn placed_signature(&self) -> Option<(usize, &Signature)> {
        let signature = self.signature.as_ref()?;
        let at = self.text.len().checked_sub(signature.after + signature.block.len())?;
        (self.text.get(at..at + signature.block.len()) == Some(signature.block.as_str())).then_some((at, signature))
    }
}

/// `signature` as it goes into a draft, set apart from the text above it: behind a "-- " line at the
/// end of a message, alone above a quote. Empty for no signature.
fn signature_block(signature: &str, above_quote: bool) -> String {
    let signature = normalized(signature);
    let signature = signature.trim();
    // The person may have written the separator into the signature; Ore adds its own where it fits.
    let signature = signature.strip_prefix("--").map_or(signature, |rest| match rest.trim_start_matches(' ') {
        rest if rest.starts_with('\n') => rest.trim_start(),
        _ => signature,
    });
    match (signature.is_empty(), above_quote) {
        (true, _) => String::new(),
        (false, true) => format!("\n\n{signature}"),
        (false, false) => format!("\n\n-- \n{signature}"),
    }
}

#[cfg(test)]
mod tests;
