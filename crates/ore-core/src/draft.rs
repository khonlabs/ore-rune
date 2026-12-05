//! A message being written: what the person typed, as they typed it, until it is sent or thrown
//! away.

use crate::address::written;
use crate::compose::normalized;
use crate::{Account, AccountId, DraftId, OutgoingAttachment, Prefill, single_line};

/// A message being written. Its address fields hold what the person typed, unread until it is
/// sent, so whatever they typed is kept as they left it, an unfinished address included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub id: DraftId,
    pub account: AccountId,
    /// The address it goes from: the account's own, or one of its aliases.
    pub from: String,
    /// Addresses as typed, separated by commas.
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    /// What it says, as the person sees and edits it: their own text, then their signature, then
    /// the quote a reply carries or the message a forward does. Lines are broken by LF.
    pub text: String,
    pub files: Vec<OutgoingAttachment>,
    /// The message it answers, without angle brackets.
    pub in_reply_to: Option<String>,
    /// The conversation it continues, oldest first, without angle brackets.
    pub references: Vec<String>,
    /// Where Ore put the account's signature, so it follows a change of account while the person
    /// leaves it as it was.
    pub signature: Signature,
}

/// The signature Ore placed in a draft's text, where it placed it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signature {
    /// The signature as placed, with the lines that set it apart from the person's text; empty
    /// while the account has none.
    pub block: String,
    /// How many bytes of the text follow it: the quote or the forwarded message, if any.
    pub after: usize,
}

impl Draft {
    /// A draft starting with `prefill`, from `account`: from the address the prefill asks for when
    /// the account sends from it, else from the account's own. The account's signature goes under
    /// the person's text: at the end of a new message, set apart by "-- " as signatures are, or
    /// above the quote or the forwarded message, without the "-- " that would make what follows
    /// read as part of it.
    pub fn start(id: DraftId, prefill: &Prefill, account: &Account) -> Self {
        let quoted = normalized(&prefill.quoted);
        let below = if quoted.is_empty() { String::new() } else { format!("\n\n{quoted}") };
        let block = signature_block(&account.signature, !below.is_empty());
        let from = prefill.from.as_deref().map(str::trim).filter(|email| account.can_send_from(email));
        Self {
            id,
            account: account.id,
            from: from.unwrap_or(&account.email).to_owned(),
            to: written(&prefill.to),
            cc: written(&prefill.cc),
            bcc: written(&prefill.bcc),
            subject: single_line(&prefill.subject).trim().to_owned(),
            text: format!("{}{block}{below}", normalized(&prefill.body)),
            files: Vec::new(),
            in_reply_to: prefill.in_reply_to.clone(),
            references: prefill.references.clone(),
            signature: Signature { block, after: below.len() },
        }
    }

    /// Where the person's own text ends: ahead of the signature Ore placed, or the whole text once
    /// they have changed it. The caret starts here.
    pub fn own_text_end(&self) -> usize {
        self.signature_at().unwrap_or(self.text.len())
    }

    /// Whether there is anything to keep: a recipient, a subject, a file, or text besides the
    /// signature as Ore placed it. A signature alone is no message.
    pub fn has_content(&self) -> bool {
        let typed = [&self.to, &self.cc, &self.bcc, &self.subject].into_iter().any(|field| !field.trim().is_empty());
        let text = match self.signature_at() {
            Some(at) => [&self.text[..at], &self.text[at + self.signature.block.len()..]].concat(),
            None => self.text.clone(),
        };
        typed || !self.files.is_empty() || !text.trim().is_empty()
    }

    /// Sends it from `email` of `account`, or from the account's own address when the account
    /// doesn't send from that. Moving to another account swaps in its signature, unless the person
    /// changed the one Ore placed.
    pub fn send_from(&mut self, account: &Account, email: &str) {
        if account.id != self.account {
            if let Some(at) = self.signature_at() {
                let block = signature_block(&account.signature, self.signature.after > 0);
                self.text.replace_range(at..at + self.signature.block.len(), &block);
                self.signature.block = block;
            }
            self.account = account.id;
        }
        let email = email.trim();
        self.from = if account.can_send_from(email) { email.to_owned() } else { account.email.clone() };
    }

    /// Where the signature Ore placed starts, while it is there as placed.
    fn signature_at(&self) -> Option<usize> {
        let Signature { block, after } = &self.signature;
        let at = self.text.len().checked_sub(after + block.len())?;
        (self.text.get(at..at + block.len()) == Some(block.as_str())).then_some(at)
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
