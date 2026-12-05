//! Whether the person's mail is there to show and, when its file couldn't be opened, what they
//! choose to do about it: open it again, or set it aside and start over on a new one.

use std::mem;
use std::path::PathBuf;

/// Whether the mail is there to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Mail {
    /// Its file is opening and loading: the window holds its place, briefly, rather than show
    /// empty mailboxes.
    Opening,
    Open,
    /// Mail can't be kept at all: why, in a sentence or two.
    Failed(String),
    /// The mail file couldn't be opened. It is as it was, for the person to look at, open again
    /// or set aside.
    Unopened(Unopened),
    /// The file couldn't be opened, and the person asked to set it aside and start over: Ore
    /// waits for them to confirm.
    ConfirmingStartOver(Unopened),
}

/// A mail file that couldn't be opened, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unopened {
    pub(crate) path: PathBuf,
    /// In a sentence or two.
    pub(crate) why: String,
}

/// What happened: the disk's answers, and what the person chose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MailEvent {
    /// The mail loaded.
    Loaded,
    Failed(String),
    Unopened(Unopened),
    /// Open the file again: whatever kept it from opening may have passed.
    TryAgain,
    /// Ask whether to set the file aside and start over.
    AskToStartOver,
    /// Keep the file where it is, after all.
    KeepFile,
    /// Set the file aside and start over on a new one.
    StartOver,
}

/// What the app does next, with the disk.
#[must_use]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MailEffect {
    None,
    /// Open the file at this path.
    Open(PathBuf),
    /// Move the file at this path aside, and open a new one in its place.
    StartOver(PathBuf),
}

/// Moves `mail` on by `event`. The disk's answers hold whatever came before them; what the
/// person chooses applies only to a file that couldn't be opened, and is otherwise ignored.
pub(crate) fn step(mail: &mut Mail, event: MailEvent) -> MailEffect {
    let (next, effect) = match (mem::replace(mail, Mail::Opening), event) {
        (_, MailEvent::Loaded) => (Mail::Open, MailEffect::None),
        (_, MailEvent::Failed(why)) => (Mail::Failed(why), MailEffect::None),
        (_, MailEvent::Unopened(unopened)) => (Mail::Unopened(unopened), MailEffect::None),
        (Mail::Unopened(unopened), MailEvent::TryAgain) => (Mail::Opening, MailEffect::Open(unopened.path)),
        (Mail::Unopened(unopened), MailEvent::AskToStartOver) => {
            (Mail::ConfirmingStartOver(unopened), MailEffect::None)
        }
        (Mail::ConfirmingStartOver(unopened), MailEvent::KeepFile) => (Mail::Unopened(unopened), MailEffect::None),
        (Mail::ConfirmingStartOver(unopened), MailEvent::StartOver) => {
            (Mail::Opening, MailEffect::StartOver(unopened.path))
        }
        (unchanged, _) => (unchanged, MailEffect::None),
    };
    *mail = next;
    effect
}

#[cfg(test)]
mod tests;
