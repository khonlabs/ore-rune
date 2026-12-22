//! What an account's server wouldn't do of what was asked of it, in words for the person: it said
//! no, or it never answered so that Ore could read it. What they did is undone here either way, and a
//! draft waits in the Outbox.

use ore_core::{Call, DraftSave, ServerError, Work};

/// What an account's server wouldn't do in the jobs taken in.
#[derive(Debug, Default)]
pub(super) struct Refused {
    /// The calls, each with why: what they did is undone here.
    pub calls: Vec<(Call, ServerError)>,
    /// The drafts it wouldn't keep, each with why: they wait in the Outbox.
    pub drafts: Vec<(DraftSave, ServerError)>,
}

impl Refused {
    /// What to tell the person of it, `account` being the account's name: none when the server
    /// refused nothing.
    pub fn told(&self, account: &str) -> impl Iterator<Item = String> + use<> {
        let calls = [Verdict::No, Verdict::Unread].map(|verdict| undone(account, verdict, &self.calls));
        let drafts = [Verdict::No, Verdict::Unread].map(|verdict| unkept(account, verdict, &self.drafts));
        calls.into_iter().chain(drafts).flatten()
    }
}

/// How a server came not to do what it was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    /// It said no.
    No,
    /// It never answered so that Ore could read it, however often it was asked: it may have done it.
    Unread,
}

impl Verdict {
    fn of(why: &ServerError) -> Self {
        if matches!(why, ServerError::Garbled(_)) { Self::Unread } else { Self::No }
    }

    /// Those of `refused` that came to nothing so, and why the first of them did.
    fn among<T>(self, refused: &[(T, ServerError)]) -> Option<(Vec<&T>, &ServerError)> {
        let mut so = refused.iter().filter(|(_, why)| Self::of(why) == self).peekable();
        let (_, why) = so.peek()?;
        Some((so.map(|(asked, _)| asked).collect(), why))
    }
}

/// What to tell the person of the calls in `refused` that `account`'s server came to `verdict` on,
/// each with why: what they did is undone here. None when there are none.
fn undone(account: &str, verdict: Verdict, refused: &[(Call, ServerError)]) -> Option<String> {
    let (calls, why) = verdict.among(refused)?;
    let count: usize = calls.iter().map(|call| call.references.len()).sum();
    let deleting = calls.iter().all(|call| call.work == Work::DeleteForever);
    let (what, so) = match (deleting, count) {
        (true, 1) => ("a message".to_owned(), "it’s back"),
        (true, count) => (format!("{count} messages"), "they’re back"),
        (false, 1) => ("your change to a message".to_owned(), "it’s undone"),
        (false, count) => (format!("your changes to {count} messages"), "they’re undone"),
    };
    Some(match (verdict, deleting) {
        (Verdict::No, true) => format!("{account} refused to delete {what} for good, so {so}. {why}"),
        (Verdict::No, false) => format!("{account} refused {what}, so {so}. {why}"),
        (Verdict::Unread, true) => {
            format!("Ore couldn’t tell whether {account} deleted {what} for good, so {so}. {why}")
        }
        (Verdict::Unread, false) => format!("Ore couldn’t tell whether {account} took {what}, so {so} here. {why}"),
    })
}

/// What to tell the person of the drafts in `refused` that `account`'s server came to `verdict` on,
/// each with why: they wait in the Outbox, kept on this computer. None when there are none.
fn unkept(account: &str, verdict: Verdict, refused: &[(DraftSave, ServerError)]) -> Option<String> {
    let (drafts, why) = verdict.among(refused)?;
    let (what, waits) = match (drafts.as_slice(), drafts[0].copy.subject.trim()) {
        ([_], "") => ("your draft".to_owned(), "it waits"),
        ([_], subject) => (format!("your draft “{subject}”"), "it waits"),
        (drafts, _) => (format!("{} of your drafts", drafts.len()), "they wait"),
    };
    Some(match verdict {
        Verdict::No => format!("{account} refused to keep {what}, so {waits} in the Outbox. {why}"),
        Verdict::Unread => format!("Ore couldn’t tell whether {account} kept {what}, so {waits} in the Outbox. {why}"),
    })
}

#[cfg(test)]
mod tests;
