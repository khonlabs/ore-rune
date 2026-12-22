//! Whether the person's mail is there to show and, when its file couldn't be opened, what they
//! choose to do about it: open it again, or set it aside and start over on a new one, unless another
//! Ore has it open. A message a `mailto:` link asks for while the mail is still opening waits for
//! it; one asked for when the mail can't be opened is dropped, and the person told.

use std::mem;
use std::path::PathBuf;

use ore_core::Prefill;
use ore_ui::format;
use rune::Tx;

use super::App;
use super::disk::Source;

/// Whether the mail is there to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Mail {
    /// Its file is opening and loading: the window holds its place, briefly, rather than show
    /// empty mailboxes. The messages `mailto:` links asked for meanwhile wait for it, in order.
    Opening(Vec<Prefill>),
    Open,
    /// Mail can't be kept at all: why, in a sentence or two.
    Failed(String),
    /// Another Ore has the mail file at this path open: the person closes it, or goes on in it.
    InUse(PathBuf),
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
    InUse(PathBuf),
    Unopened(Unopened),
    /// Open the file again: whatever kept it from opening may have passed.
    TryAgain,
    /// Ask whether to set the file aside and start over.
    AskToStartOver,
    /// Keep the file where it is, after all.
    KeepFile,
    /// Set the file aside and start over on a new one.
    StartOver,
    /// A `mailto:` link asked for this message to be written. Boxed, as it is far larger than the
    /// others.
    Write(Box<Prefill>),
}

/// What the app does next.
#[must_use]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MailEffect {
    None,
    /// Open the file at this path.
    Open(PathBuf),
    /// Move the file at this path aside, and open a new one in its place.
    StartOver(PathBuf),
    /// Open a composer for each of these messages, in order.
    Write(Vec<Prefill>),
    /// Say that the messages links asked for can't be written: the mail couldn't be opened.
    Unwritten,
}

/// Moves `mail` on by `event`. The disk's answers hold whatever came before them; what the
/// person chooses applies only to a file that couldn't be opened, and is otherwise ignored. A
/// message asked for is written once the mail is open; with no mail to write from, it is dropped,
/// and the person told.
pub(crate) fn step(mail: &mut Mail, event: MailEvent) -> MailEffect {
    let (next, effect) = match (mem::replace(mail, Mail::Opening(Vec::new())), event) {
        (Mail::Opening(waiting), MailEvent::Loaded) if !waiting.is_empty() => (Mail::Open, MailEffect::Write(waiting)),
        (_, MailEvent::Loaded) => (Mail::Open, MailEffect::None),
        (Mail::Opening(mut waiting), MailEvent::Write(prefill)) => {
            waiting.push(*prefill);
            (Mail::Opening(waiting), MailEffect::None)
        }
        (Mail::Open, MailEvent::Write(prefill)) => (Mail::Open, MailEffect::Write(vec![*prefill])),
        (unopened, MailEvent::Write(_)) => (unopened, MailEffect::Unwritten),
        (before, MailEvent::Failed(why)) => (Mail::Failed(why), dropped(&before)),
        (before, MailEvent::InUse(path)) => (Mail::InUse(path), dropped(&before)),
        (Mail::InUse(path), MailEvent::TryAgain) => (Mail::Opening(Vec::new()), MailEffect::Open(path)),
        (before, MailEvent::Unopened(unopened)) => (Mail::Unopened(unopened), dropped(&before)),
        (Mail::Unopened(unopened), MailEvent::TryAgain) => (Mail::Opening(Vec::new()), MailEffect::Open(unopened.path)),
        (Mail::Unopened(unopened), MailEvent::AskToStartOver) => {
            (Mail::ConfirmingStartOver(unopened), MailEffect::None)
        }
        (Mail::ConfirmingStartOver(unopened), MailEvent::KeepFile) => (Mail::Unopened(unopened), MailEffect::None),
        (Mail::ConfirmingStartOver(unopened), MailEvent::StartOver) => {
            (Mail::Opening(Vec::new()), MailEffect::StartOver(unopened.path))
        }
        (unchanged, _) => (unchanged, MailEffect::None),
    };
    *mail = next;
    effect
}

impl App {
    /// Moves the mail's state on by `event`, and has the disk do what that asks.
    pub(crate) fn step_mail(&mut self, event: MailEvent) {
        match step(&mut self.mail, event) {
            MailEffect::None => {}
            MailEffect::Open(path) => self.disk.open(Source::File(path)),
            // Named for the moment the person confirmed.
            MailEffect::StartOver(path) => self.disk.start_over(path, format::file_stamp(format::now())),
            MailEffect::Write(messages) => self.write_links(messages),
            MailEffect::Unwritten => self.links_unwritten(),
        }
    }

    /// Shows the mail file that couldn't be opened in the system's file manager.
    pub(crate) fn show_mail_file(&mut self, tx: &mut Tx) {
        let (Mail::Unopened(unopened) | Mail::ConfirmingStartOver(unopened)) = &self.mail else { return };
        if let Err(err) = tx.reveal_path(&unopened.path) {
            self.tell(format!("Couldn’t show the file: {err}."));
        }
    }
}

/// What becomes of the messages `before` held for the mail to open, now that it won't.
fn dropped(before: &Mail) -> MailEffect {
    match before {
        Mail::Opening(waiting) if !waiting.is_empty() => MailEffect::Unwritten,
        _ => MailEffect::None,
    }
}

#[cfg(test)]
mod tests;
