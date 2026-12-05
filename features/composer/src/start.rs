//! How a composer starts: at once for a new message, a draft kept here or a message whose sending
//! was taken back; once the host has read it for an answer to a message or a draft written
//! elsewhere. What it starts with that falls short of what was asked for (a quote of the preview
//! alone, a file left behind), it says.

use ore_core::{AccountId, Answer, Draft, DraftId, MailStore, MessageId, OutgoingAttachment, Prefill, compose};
use ore_ui::format;

use crate::ComposerHost;
use crate::asking::Asking;
use crate::dock::{ComposerId, Opened, Stage};
use crate::writing::Writing;

/// What a composer is opened for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// A new message, blank or with what a mailto link filled in: from the account the prefill
    /// names, else the first.
    New(Prefill),
    /// A reply, a reply to everyone or a forward of a message.
    Answer(MessageId, Answer),
    /// The draft a message in Drafts is, to go on writing.
    Edit(MessageId),
    /// A message whose sending was taken back, as it was.
    Restore(Draft),
}

/// What the host read for a composer to start from: the text and files of the message it answers,
/// or of the draft written elsewhere it goes on with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Original {
    /// What the message says, plain, quoted lines marked; `None` when its body isn't on this
    /// device or can't be read.
    pub text: Option<String>,
    /// Whether it was written with formatting the text leaves out.
    pub formatted: bool,
    /// Its files, when they were asked for.
    pub files: Vec<OutgoingAttachment>,
    /// The names of its files that couldn't be read.
    pub missing: Vec<String>,
}

/// Opens a composer for `request`, or brings forward the one already open for it. False when
/// there is nothing to write from: no account, or no message to answer.
pub(crate) fn open<H: ComposerHost>(host: &mut H, request: Request) -> bool {
    if let Some(open) = already_open(host, &request) {
        host.dock_mut().expand(open);
        return true;
    }
    match request {
        Request::New(prefill) => {
            let id = host.new_draft_id();
            let store = host.store();
            let Some(account) = prefill.account.and_then(|a| store.account(a)).or_else(|| store.accounts().first())
            else {
                return false;
            };
            let draft = Draft::start(id, &prefill, account);
            add_writing(host, Opened::New, Writing::new(draft, None), None);
        }
        Request::Restore(draft) => add_writing(host, Opened::New, Writing::new(draft, None), None),
        Request::Edit(message) => match host.store().draft(message).cloned() {
            Some(draft) => add_writing(host, Opened::Edit(message), Writing::new(draft, None), None),
            None if host.store().message(message).is_some() => {
                let id = host.dock_mut().add(Opened::Edit(message), Stage::Preparing);
                host.read_message(id, message, true);
            }
            None => return false,
        },
        Request::Answer(message, answer) => {
            if host.store().message(message).is_none() {
                return false;
            }
            let id = host.dock_mut().add(Opened::Answer(message, answer), Stage::Preparing);
            host.read_message(id, message, answer == Answer::Forward);
        }
    }
    true
}

/// Starts composer `id`, waiting for what it starts from, with `original`, the host's reading of
/// it. Nothing happens once it has started or closed.
pub(crate) fn read<H: ComposerHost>(host: &mut H, id: ComposerId, original: Original) {
    let Some(composer) = host.dock().composer(id) else { return };
    if !matches!(composer.stage, Stage::Preparing) {
        return;
    }
    let opened_for = composer.opened_for;
    let draft_id = host.new_draft_id();
    let store = host.store();
    let started = match opened_for {
        Opened::Answer(message, answer) => answered(store, message, answer, draft_id, original),
        Opened::Edit(message) => taken_up(store, message, draft_id, original),
        Opened::New => return,
    };
    let dock = host.dock_mut();
    match started {
        Some((writing, alert)) => {
            dock.start(id, writing);
            if let Some(composer) = dock.composer_mut(id) {
                composer.asking = alert;
            }
        }
        // No account left to write from.
        None => {
            dock.remove(id);
        }
    }
}

/// The composer already open for `request`, if one is.
fn already_open<H: ComposerHost>(host: &H, request: &Request) -> Option<ComposerId> {
    let dock = host.dock();
    match request {
        Request::New(_) => None,
        Request::Answer(message, answer) => dock.opened_for(Opened::Answer(*message, *answer)),
        Request::Edit(message) => dock
            .opened_for(Opened::Edit(*message))
            .or_else(|| host.store().draft(*message).and_then(|draft| dock.writing_draft(&draft.id))),
        Request::Restore(draft) => dock.writing_draft(&draft.id),
    }
}

fn add_writing<H: ComposerHost>(host: &mut H, opened_for: Opened, writing: Writing, alert: Option<Asking>) {
    let dock = host.dock_mut();
    let id = dock.add(opened_for, Stage::Writing(Box::new(writing)));
    if let Some(composer) = dock.composer_mut(id) {
        composer.asking = alert;
    }
}

/// An answer to `message`, quoting what `original` read of it, or its preview without that. A
/// forward carries its files.
fn answered(
    store: &MailStore,
    message: MessageId,
    answer: Answer,
    id: DraftId,
    original: Original,
) -> Option<(Writing, Option<Asking>)> {
    let found = store.message(message);
    let text = original.text.as_deref().or(found.map(|found| found.preview.as_str())).unwrap_or_default();
    let Some(prefill) = found.and_then(|found| compose::answer(store, found, text, answer, &format::zone())) else {
        return blank(store, None, id, original_unavailable());
    };
    let account = store.account(prefill.account?)?;
    let mut draft = Draft::start(id, &prefill, account);
    let alert = match answer {
        Answer::Reply | Answer::ReplyAll => original.text.is_none().then(reply_incomplete),
        Answer::Forward => {
            draft.files = original.files;
            forward_incomplete(original.text.is_none(), &original.missing)
        }
    };
    Some((Writing::new(draft, None), alert))
}

/// The draft written elsewhere `message` is, taken up as draft `id` with what `original` read of
/// it. When its body can't be read, a blank message starts instead, apart from it, and says so.
fn taken_up(
    store: &MailStore,
    message: MessageId,
    id: DraftId,
    original: Original,
) -> Option<(Writing, Option<Asking>)> {
    let found = store.message(message);
    let account = found.and_then(|found| store.account(found.account));
    let (Some(found), Some(account), Some(text)) = (found, account, original.text.as_deref()) else {
        return blank(store, found.map(|found| found.account), id, draft_unavailable());
    };
    let draft = Draft::take_up(id, found, account, text, original.files);
    let alert = if original.missing.is_empty() {
        original.formatted.then(formatting_not_kept)
    } else {
        Some(draft_incomplete(&original.missing))
    };
    Some((Writing::new(draft, Some(message)), alert))
}

/// A blank message from `account`, else the first account, saying `alert`; none without an account.
fn blank(
    store: &MailStore,
    account: Option<AccountId>,
    id: DraftId,
    alert: Asking,
) -> Option<(Writing, Option<Asking>)> {
    let account = account.and_then(|a| store.account(a)).or_else(|| store.accounts().first())?;
    let draft = Draft::start(id, &Prefill::default(), account);
    Some((Writing::new(draft, None), Some(alert)))
}

/// What a forward says it left out: the original's text, read only as far as its preview, or its
/// files that couldn't be read.
fn forward_incomplete(text_missing: bool, missing: &[String]) -> Option<Asking> {
    let said = match (text_missing, missing.is_empty()) {
        (false, true) => return None,
        (true, true) => "The original message couldn’t be read in full, so only its preview is included.".to_owned(),
        (false, false) => format!("Couldn’t attach {} from the original message.", listed(missing)),
        (true, false) => format!(
            "The original message couldn’t be read in full, so only its preview is included, and {} couldn’t be attached.",
            listed(missing)
        ),
    };
    Some(Asking::alert("Forward Incomplete", format!("{said} Check your connection, then forward it again.")))
}

/// `names`, each in quotes, as a sentence lists them: “a”, “b” and “c”.
pub(crate) fn listed(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("“{name}”")).collect();
    match quoted.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

fn original_unavailable() -> Asking {
    Asking::alert(
        "Original Message Unavailable",
        "The message couldn’t be opened. It may have been deleted meanwhile, so this one starts empty.",
    )
}

fn reply_incomplete() -> Asking {
    Asking::alert(
        "Reply Incomplete",
        "The original message couldn’t be read in full, so only its preview is quoted. Check your connection, then \
         reply again.",
    )
}

fn draft_unavailable() -> Asking {
    Asking::alert(
        "Draft Unavailable",
        "The draft couldn’t be opened to edit, so this message starts empty. Check your connection, then open it \
         again.",
    )
}

fn draft_incomplete(missing: &[String]) -> Asking {
    Asking::alert("Draft Incomplete", format!("Couldn’t open {} from the draft.", listed(missing)))
}

fn formatting_not_kept() -> Asking {
    Asking::alert(
        "Formatting Not Kept",
        "This draft was written with formatting, which Ore doesn’t edit. It opens as plain text, and saving a change \
         replaces the formatted copy.",
    )
}

#[cfg(test)]
mod tests;
