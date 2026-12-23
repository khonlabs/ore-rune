//! How a composer starts: at once for a new message or a draft kept here; once the host has read
//! it for an answer to a message or a draft written elsewhere. What it starts with that falls
//! short of what was asked for (a quote of the preview alone, a file left behind), it says.

use std::path::PathBuf;

use ore_core::{
    Account, AccountId, Answer, Attachment, Draft, DraftId, InlineImage, MailStore, Message, MessageId,
    OutgoingAttachment, Prefill, compose,
};
use ore_ui::format;

use crate::answering::{self, Carrying};
use crate::asking::{Alert, tell};
use crate::autosave::{Effect, Event};
use crate::dock::{ComposerId, Opened, Seat, Stage};
use crate::files::{self, Place};
use crate::preparing::{Given, Preparing};
use crate::writing::{Field, Writing};
use crate::{ComposerHost, following, inline, save};

/// What a composer is opened for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// A new message, blank or with what a mailto link filled in: from the account the prefill
    /// names, else the first. Boxed, as it is far larger than the others.
    New(Box<Prefill>),
    /// A reply, a reply to everyone or a forward of a message.
    Answer(MessageId, Answer),
    /// The draft a message in Drafts is, to go on writing: one kept here, or one written elsewhere.
    Edit(MessageId),
}

/// What the host read for a composer to start from: the text and files of the message it answers,
/// or of the draft written elsewhere it goes on with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Original {
    /// What the message says, plain, quoted lines marked; `None` when its body isn't on this
    /// device or can't be read.
    pub text: Option<String>,
    /// Its HTML as it goes inside another message, when it has some: it was written with
    /// formatting the text leaves out.
    pub html: Option<String>,
    /// The pictures its HTML shows from the message itself.
    pub images: Vec<InlineImage>,
    /// Its files, when they were asked for.
    pub files: Vec<OutgoingAttachment>,
    /// The names of its files that couldn't be read.
    pub missing: Vec<String>,
}

impl Original {
    /// Whether all that was asked for was read: what is missing may yet come from its server.
    pub fn is_whole(&self) -> bool {
        self.text.is_some() && self.missing.is_empty()
    }
}

/// How a composer starts: what it writes, and what there is to tell of what it started without.
type Started = (Writing, Option<Alert>);

/// Opens a composer for `request`, or brings forward the one already open for it. False when
/// there is nothing to write from: no account, or no message to answer.
pub(crate) fn open<H: ComposerHost>(host: &mut H, request: Request) -> bool {
    open_saying(host, request, String::new(), 0.0)
}

/// Opens a composer for `request` whose message starts out saying `saying`, written for the
/// person to read over. One already open for it comes forward and takes the text at `now`, where
/// the person is in its message. False when there is nothing to write from.
pub(crate) fn open_saying<H: ComposerHost>(host: &mut H, request: Request, saying: String, now: f64) -> bool {
    if let Some(open) = already_open(host, &request) {
        inline::bring_in_sight(host, open);
        if !saying.is_empty()
            && let Some(composer) = host.dock_mut().composer_mut(open)
        {
            match &mut composer.stage {
                Stage::Preparing(preparing) => preparing.saying = saying,
                Stage::Writing(writing) => writing.insert(&saying, now),
            }
        }
        return true;
    }
    match request {
        Request::New(mut prefill) => {
            let written = !saying.is_empty();
            if written {
                prefill.body = saying;
            }
            let id = host.new_draft_id();
            let store = host.store();
            let Some(account) = prefill.account.and_then(|a| store.account(a)).or_else(|| store.accounts().first())
            else {
                return false;
            };
            let draft = Draft::start(id, &prefill, account);
            let id = add_writing(host, Opened::New, Writing::new(draft, None));
            if written {
                keep(host, id);
            }
        }
        Request::Edit(message) => match host.store().draft(message).cloned() {
            Some(draft) => {
                add_writing(host, Opened::Edit(message), Writing::new(draft, Some(message)));
                // Its address may be one its account sent from when it was written, and no more.
                following::follow_accounts(host);
            }
            None if host.store().message(message).is_some() => {
                let id = host.dock_mut().add(Opened::Edit(message), Seat::Corner, Stage::Preparing(Box::default()));
                host.read_message(id, message, true);
            }
            None => return false,
        },
        Request::Answer(message, answer) => {
            if host.store().message(message).is_none() {
                return false;
            }
            // Under its conversation where the reader shows that, as Gmail writes an answer.
            let seat = if host.answers_here(message) { Seat::Inline } else { Seat::Corner };
            let id = host.dock_mut().add(
                Opened::Answer(message, answer),
                seat,
                Stage::Preparing(Box::new(Preparing::saying(saying))),
            );
            host.read_message(id, message, answer == Answer::Forward);
        }
    }
    true
}

/// Opens a composer going on with `draft`, kept in Drafts no longer, and puts it back there at once.
pub(crate) fn go_on<H: ComposerHost>(host: &mut H, draft: Draft) {
    let id = add_writing(host, Opened::New, Writing::new(draft, None));
    following::follow_accounts(host);
    keep(host, id);
}

/// Keeps composer `id`'s draft at once, as it holds something of the person's from its start that is
/// kept nowhere yet: closed without a word more, it is in Drafts.
fn keep<H: ComposerHost>(host: &mut H, id: ComposerId) {
    if host.dock_mut().writing_mut(id).map(|writing| writing.saving.step(Event::Changed)) == Some(Effect::Save) {
        save(host, id);
    }
}

/// Opens a composer for a new message as `prefill` fills it in, carrying `files`: messages
/// forwarded as attachments, say. False when there is no account to write from.
pub(crate) fn open_with_files<H: ComposerHost>(
    host: &mut H,
    prefill: &Prefill,
    files: Vec<OutgoingAttachment>,
) -> bool {
    let id = host.new_draft_id();
    let store = host.store();
    let Some(account) = prefill.account.and_then(|a| store.account(a)).or_else(|| store.accounts().first()) else {
        return false;
    };
    let mut draft = Draft::start(id, prefill, account);
    draft.files = files;
    let id = add_writing(host, Opened::New, Writing::new(draft, None));
    keep(host, id);
    true
}

/// Starts composer `id`, waiting for what it starts from, with `original`, the host's reading of
/// it, and what the person had it hold meanwhile ([`start`]); or has one the person made a
/// forward of carry it ([`answering::carry`]). Nothing happens once it has started, waiting for
/// nothing more, or closed.
pub(crate) fn read<H: ComposerHost>(host: &mut H, id: ComposerId, original: Original) {
    let Some(composer) = host.dock().composer(id) else { return };
    if composer.carrying == Carrying::Asked {
        return answering::carry(host, id, original);
    }
    let Stage::Preparing(preparing) = &composer.stage else { return };
    let (opened_for, saying) = (composer.opened_for, preparing.saying.clone());
    let draft_id = host.new_draft_id();
    let store = host.store();
    let started = match opened_for {
        Opened::Answer(message, answer) => answered(store, message, answer, draft_id, original, saying),
        Opened::Edit(message) => taken_up(store, message, draft_id, original),
        Opened::New => return,
    };
    match started {
        Some((writing, alert)) => {
            let carrying = match opened_for {
                Opened::Answer(_, Answer::Forward) => Carrying::Carried(writing.draft.files.clone()),
                Opened::Answer(..) | Opened::Edit(_) | Opened::New => Carrying::Nothing,
            };
            // It goes on apart from the draft it was opened for: opening that again opens that one.
            let is_apart = matches!(opened_for, Opened::Edit(_)) && writing.filed.is_none();
            if let Some(composer) = host.dock_mut().composer_mut(id) {
                composer.carrying = carrying;
                if is_apart {
                    composer.opened_for = Opened::New;
                }
            }
            start(host, id, writing, opened_for.ahead_field());
            if let Some(alert) = alert {
                tell(host, id, alert);
            }
        }
        // No account left to write from.
        None => {
            host.dock_mut().remove(id);
        }
    }
}

/// What composer `id` waits for won't come, its message gone with `account`, of the host's still:
/// what it held ahead goes on as a new message from there, in the corner. Holding nothing, it
/// closes.
pub(crate) fn go_on_without<H: ComposerHost>(host: &mut H, id: ComposerId, account: &Account) {
    let Some(composer) = host.dock().composer(id) else { return };
    let Stage::Preparing(preparing) = &composer.stage else { return };
    let (field, saying) = (composer.opened_for.ahead_field(), preparing.saying.clone());
    if !composer.holds_theirs() {
        host.dock_mut().remove(id);
        return;
    }
    let prefill = Prefill { body: saying, ..Prefill::default() };
    let writing = Writing::new(Draft::start(host.new_draft_id(), &prefill, account), None);
    let dock = host.dock_mut();
    if let Some(composer) = dock.composer_mut(id) {
        composer.opened_for = Opened::New;
    }
    dock.pop_out(id);
    start(host, id, writing, field);
}

/// Composer `id`, which waited for this, starts writing `writing`, and takes up what the person had it
/// hold meanwhile: what they typed ahead goes on in `field`, where they typed it, and what they attached
/// goes in after. What is theirs of it is kept at once.
fn start<H: ComposerHost>(host: &mut H, id: ComposerId, mut writing: Writing, field: Option<Field>) {
    let Some(Stage::Preparing(preparing)) = host.dock_mut().composer_mut(id).map(|composer| &mut composer.stage) else {
        return;
    };
    let mut theirs = !preparing.saying.is_empty();
    if let Some(field) = field {
        theirs |= writing.take_up(field, preparing.ahead.clone());
    }
    let given = std::mem::take(&mut preparing.given);
    let mut paths: Vec<(PathBuf, Place)> = Vec::new();
    for given in given {
        match given {
            Given::File(path, into) => paths.push((path, into)),
            Given::Picture(picture, into) => {
                writing.give(picture, into);
                theirs = true;
            }
        }
    }
    host.dock_mut().start(id, writing);
    for each in paths.chunk_by(|(_, one), (_, next)| one == next) {
        let into = each[0].1;
        files::expect(host, id, each.iter().map(|(path, _)| path.clone()).collect(), into);
    }
    if theirs {
        keep(host, id);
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
    }
}

fn add_writing<H: ComposerHost>(host: &mut H, opened_for: Opened, writing: Writing) -> ComposerId {
    host.dock_mut().add(opened_for, Seat::Corner, Stage::Writing(Box::new(writing)))
}

/// An answer to `message`, quoting what `original` read of it, or its preview without that, and
/// starting out saying `saying`. A forward carries its files.
fn answered(
    store: &MailStore,
    message: MessageId,
    answer: Answer,
    id: DraftId,
    original: Original,
    saying: String,
) -> Option<Started> {
    let found = store.message(message);
    let text = original.text.as_deref().or(found.map(|found| found.preview.as_str())).unwrap_or_default();
    let html = original.html.as_deref();
    let answering = found.and_then(|found| compose::answer(store, found, text, html, answer, &format::zone()));
    let Some(mut prefill) = answering else {
        return blank(store, None, id, saying, original_unavailable());
    };
    if let Some(enclosure) = &mut prefill.enclosure {
        enclosure.images = original.images;
    }
    prefill.body = saying;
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
/// it. Its first save takes that one's place, here and on the server, so it does so only when it
/// holds all of it. A file of it that couldn't be read stays where it is: a copy starts without
/// it, apart from the draft, and says so. When its body can't be read, so does a blank message.
fn taken_up(store: &MailStore, message: MessageId, id: DraftId, original: Original) -> Option<Started> {
    let found = store.message(message);
    let account = found.and_then(|found| store.account(found.account));
    let (Some(found), Some(account), Some(text)) = (found, account, original.text.as_deref()) else {
        return blank(store, found.map(|found| found.account), id, String::new(), draft_unavailable());
    };
    let mut files = original.files;
    files.extend(original.images.into_iter().map(|image| as_file(image, found)));
    let draft = Draft::take_up(id, found, account, text, files);
    if !original.missing.is_empty() {
        return Some((Writing::new(draft, None), Some(draft_incomplete(&original.missing))));
    }
    Some((Writing::new(draft, Some(message)), original.html.is_some().then(formatting_not_kept)))
}

/// `image`, which the page of `message` shows, as a file of its own, under the name the message
/// gives it.
fn as_file(image: InlineImage, message: &Message) -> OutgoingAttachment {
    let InlineImage { content_id, mime_type, data } = image;
    let is_it = |part: &&Attachment| part.content_id.as_deref().is_some_and(|id| id.eq_ignore_ascii_case(&content_id));
    let named = message.attachments.listed().iter().find(is_it).map(|part| part.name.trim());
    let name = named.filter(|name| !name.is_empty()).map_or_else(
        || mime_type.split_once('/').map_or_else(|| "image".to_owned(), |(_, kind)| format!("image.{kind}")),
        str::to_owned,
    );
    OutgoingAttachment { name, mime_type, data }
}

/// A message from `account`, else the first account, that says `saying` alone, and `alert` over it;
/// none without an account.
fn blank(store: &MailStore, account: Option<AccountId>, id: DraftId, saying: String, alert: Alert) -> Option<Started> {
    let account = account.and_then(|a| store.account(a)).or_else(|| store.accounts().first())?;
    let draft = Draft::start(id, &Prefill { body: saying, ..Prefill::default() }, account);
    Some((Writing::new(draft, None), Some(alert)))
}

/// What a forward says it left out: the original's text, read only as far as its preview, or its
/// files that couldn't be read.
pub(crate) fn forward_incomplete(text_missing: bool, missing: &[String]) -> Option<Alert> {
    let said = match (text_missing, missing.is_empty()) {
        (false, true) => return None,
        (true, true) => "The original message couldn’t be read in full, so only its preview is included.".to_owned(),
        (false, false) => format!("Couldn’t attach {} from the original message.", listed(missing)),
        (true, false) => format!(
            "The original message couldn’t be read in full, so only its preview is included, and {} couldn’t be attached.",
            listed(missing)
        ),
    };
    Some(Alert::new("Forward Incomplete", format!("{said} Check your connection, then forward it again.")))
}

/// The most names a sentence lists: more would hide what it has to say.
const LISTED: usize = 5;

/// `names`, each in quotes, as a sentence lists them: “a”, “b” and “c”, or, of many, the first and how
/// many more.
pub(crate) fn listed(names: &[String]) -> String {
    let quoted = |names: &[String]| names.iter().map(|name| format!("“{name}”")).collect::<Vec<_>>().join(", ");
    match names {
        [] => String::new(),
        [name] => quoted(std::slice::from_ref(name)),
        [rest @ .., last] if names.len() <= LISTED => format!("{} and “{last}”", quoted(rest)),
        _ => format!("{} and {} more", quoted(&names[..LISTED - 1]), names.len() - (LISTED - 1)),
    }
}

fn original_unavailable() -> Alert {
    Alert::new(
        "Original Message Unavailable",
        "The message couldn’t be opened. It may have been deleted meanwhile, so this one starts empty.",
    )
}

fn reply_incomplete() -> Alert {
    Alert::new(
        "Reply Incomplete",
        "The original message couldn’t be read in full, so only its preview is quoted. Check your connection, then \
         reply again.",
    )
}

fn draft_unavailable() -> Alert {
    Alert::new(
        "Draft Unavailable",
        "The draft couldn’t be opened to edit, so this message starts empty. Check your connection, then open it \
         again.",
    )
}

fn draft_incomplete(missing: &[String]) -> Alert {
    let it = if missing.len() == 1 { "it" } else { "them" };
    Alert::new(
        "Draft Incomplete",
        format!(
            "Couldn’t open {}, so this is a copy of the draft without {it}. The draft itself stays in Drafts as it was.",
            listed(missing)
        ),
    )
}

fn formatting_not_kept() -> Alert {
    Alert::new(
        "Formatting Not Kept",
        "This draft was written with formatting, which Ore doesn’t edit. It opens as plain text, its pictures as \
         files, and saving a change replaces the formatted copy.",
    )
}

#[cfg(test)]
mod tests;
