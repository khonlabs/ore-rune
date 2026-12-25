//! How a composer starts: at once for a new message or a draft kept here; once the host has read
//! it for an answer to a message or a draft written elsewhere. What it starts with that falls
//! short of what was asked for (a quote of the preview alone, a file left behind), it says.

use std::path::PathBuf;

use ore_core::{
    Account, AccountId, Answer, Draft, DraftId, DraftVersion, InlineImage, LeftOut, MailStore, MessageId, Missing,
    OutgoingAttachment, Prefill, TakenUp, Timestamp, compose,
};
use ore_ui::format;

use crate::answering::{self, Carrying};
use crate::asking::{Alert, tell};
use crate::autosave::{Effect, Event};
use crate::dock::{ComposerId, Opened, Seat, Stage};
use crate::elsewhere::Elsewhere;
use crate::files::{self, Place};
use crate::leaving::go_on_leaving;
use crate::preparing::{Given, Preparing};
use crate::writing::{Field, Writing};
use crate::{ComposerHost, elsewhere, following, inline, left_out, save};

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

/// What a composer needs of a message to start from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    /// What it says, for a reply to quote.
    Quoted,
    /// What it says and its files, for a forward to carry.
    Forwarded,
    /// What a draft written elsewhere says, for the composer to go on with it, and its files.
    Draft,
}

/// What the host read for a composer to start from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Original {
    /// What the message says, read as the composer needs it ([`Reads`]); `None` when its body isn't on
    /// this device or can't be read.
    pub says: Option<Says>,
    /// Its files, when they were asked for.
    pub files: Vec<OutgoingAttachment>,
    /// Its files that couldn't be read.
    pub missing: Missing,
}

/// What a message says, as a composer starts from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Says {
    /// To enclose in an answer.
    Enclosed(Enclosing),
    /// To go on with: a draft's. Boxed, as it is far larger than the other.
    Draft(Box<TakenUp>),
}

/// What a message says, to go inside an answer to it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Enclosing {
    /// It as plain text, quoted lines marked.
    pub text: String,
    /// Its HTML as it goes inside another message, when it has some.
    pub html: Option<String>,
    /// The pictures its HTML shows from the message itself.
    pub images: Vec<InlineImage>,
}

impl Says {
    /// Whether it holds the picture of Content-ID `id`, as Ore sends it.
    pub fn shows(&self, id: &str) -> bool {
        let holds = |images: &[InlineImage]| images.iter().any(|image| image.content_id == id);
        match self {
            Self::Enclosed(enclosing) => holds(&enclosing.images),
            Self::Draft(said) => {
                holds(&said.pictures) || said.enclosure.as_ref().is_some_and(|enclosure| holds(&enclosure.images))
            }
        }
    }
}

impl Original {
    /// Whether all that was asked for was read: what is missing may yet come from its server.
    pub fn is_whole(&self) -> bool {
        self.says.is_some() && self.missing == Missing::Nothing
    }

    /// What it says, to enclose in an answer.
    pub(crate) fn enclosing(&self) -> Option<&Enclosing> {
        match &self.says {
            Some(Says::Enclosed(enclosing)) => Some(enclosing),
            Some(Says::Draft(_)) | None => None,
        }
    }
}

/// How a composer starts: what it writes, what it carries of a message it forwards, and what there is to
/// tell of what it started without.
pub(crate) type Started = (Writing, Carrying, Option<Alert>);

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
                Stage::Preparing(preparing) => {
                    preparing.saying = saying;
                    keep(host, open);
                }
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
            let Some(draft) = new_draft(host, &prefill) else { return false };
            let id = add_writing(host, Opened::New, Writing::new(draft, None));
            if written {
                keep(host, id);
            }
        }
        Request::Edit(message) => match host.store().draft(message).cloned() {
            Some(draft) => {
                add_writing(host, Opened::Edit(message), Writing::new(draft, Some(message)));
            }
            None if host.store().message(message).is_some() => {
                let version = host.store().draft_version(message).cloned();
                let preparing = Box::new(Preparing { version, ..Preparing::new(host.new_draft_id()) });
                let id = host.dock_mut().add(Opened::Edit(message), Seat::Corner, Stage::Preparing(preparing));
                host.read_message(id, message, Reads::Draft);
            }
            None => return false,
        },
        Request::Answer(message, answer) => {
            if host.store().message(message).is_none() {
                return false;
            }
            // Under its conversation where the reader shows that, as Gmail writes an answer.
            let seat = if host.answers_here(message) { Seat::Inline } else { Seat::Corner };
            let written = !saying.is_empty();
            let preparing = Box::new(Preparing { saying, ..Preparing::new(host.new_draft_id()) });
            let id = host.dock_mut().add(Opened::Answer(message, answer), seat, Stage::Preparing(preparing));
            if written {
                keep(host, id);
            }
            host.read_message(id, message, if answer == Answer::Forward { Reads::Forwarded } else { Reads::Quoted });
        }
    }
    true
}

/// Goes on with `draft`, kept in Drafts no longer, and puts it back there at once: in the composer that sent
/// it, as that was, where the person sees it, or in one of its own. It waited for `was_for`, if for any time.
pub(crate) fn go_on<H: ComposerHost>(host: &mut H, draft: Draft, was_for: Option<Timestamp>) {
    let id = match host.dock_mut().take_back(&draft) {
        Some(id) => {
            inline::bring_in_sight(host, id);
            id
        }
        None => add_writing(host, Opened::New, Writing::new(draft, None)),
    };
    if let Some(writing) = host.dock_mut().writing_mut(id) {
        writing.was_for = was_for;
    }
    following::follow_accounts(host);
    keep(host, id);
}

/// Keeps composer `id`'s draft at once, as it holds something of the person's from its start that is
/// kept nowhere yet: closed without a word more, it is in Drafts.
pub(crate) fn keep<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let changed = host.dock_mut().composer_mut(id).map(|composer| composer.saving_mut().step(Event::Changed));
    if changed == Some(Effect::Save) {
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
    let Some(mut draft) = new_draft(host, prefill) else { return false };
    draft.files = files;
    let id = add_writing(host, Opened::New, Writing::new(draft, None));
    keep(host, id);
    true
}

/// The draft of a new message as `prefill` fills it in; none with no account to write from.
fn new_draft<H: ComposerHost>(host: &mut H, prefill: &Prefill) -> Option<Draft> {
    let id = host.new_draft_id();
    Some(Draft::start(id, prefill, writes_from(host.store(), prefill.account)?))
}

/// The account a new message goes from: `named` while the person has it, else their first.
fn writes_from(store: &MailStore, named: Option<AccountId>) -> Option<&Account> {
    named.and_then(|account| store.account(account)).or_else(|| store.accounts().first())
}

/// Starts composer `id`, waiting for what it starts from, with `original`, the host's reading of
/// it, and what the person had it hold meanwhile ([`start`]); or has one the person made a
/// forward of carry it ([`answering::carry`]), or one that took a draft up see what was written there
/// since ([`elsewhere::read`]). Nothing happens once it has started, waiting for nothing more, or closed.
pub(crate) fn read<H: ComposerHost>(host: &mut H, id: ComposerId, original: Original) {
    let Some(composer) = host.dock().composer(id) else { return };
    if composer.carrying == Carrying::Asked {
        return answering::carry(host, id, original);
    }
    if composer.awaits_version() {
        return elsewhere::read(host, id, original);
    }
    let Stage::Preparing(preparing) = &composer.stage else { return };
    let (opened_for, saying, version) = (composer.opened_for, preparing.saying.clone(), preparing.version.clone());
    let draft_id = preparing.draft.clone();
    let store = host.store();
    let started = match opened_for {
        Opened::Answer(message, answer) => answered(store, message, answer, draft_id, original, saying),
        Opened::Edit(message) => taken_up(store, message, draft_id, version, original),
        Opened::New => return,
    };
    match started {
        Some((writing, carrying, alert)) => {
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
            go_on_leaving(host, id);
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
    let writing = Writing::new(Draft::start(preparing.draft.clone(), &prefill, account), None);
    let dock = host.dock_mut();
    if let Some(composer) = dock.composer_mut(id) {
        composer.opened_for = Opened::New;
    }
    dock.pop_out(id);
    start(host, id, writing, field);
}

/// Composer `id`, which waited for this, starts writing `writing`, and takes up what the person had it
/// hold meanwhile: what they typed ahead goes on in `field`, where they typed it, and what they attached
/// goes in after. It is kept at once where any of it is theirs, or was kept already.
fn start<H: ComposerHost>(host: &mut H, id: ComposerId, mut writing: Writing, field: Option<Field>) {
    let Some(Stage::Preparing(preparing)) = host.dock_mut().composer_mut(id).map(|composer| &mut composer.stage) else {
        return;
    };
    let mut theirs = !preparing.saying.is_empty() || preparing.filed.is_some();
    writing.filed = writing.filed.or(preparing.filed);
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
    let enclosing = original.enclosing();
    let text = enclosing.map(|enclosing| enclosing.text.as_str()).or(found.map(|found| found.preview.as_str()));
    let html = enclosing.and_then(|enclosing| enclosing.html.as_deref());
    let answering =
        found.and_then(|found| compose::answer(store, found, text.unwrap_or_default(), html, answer, &format::zone()));
    let Some(mut prefill) = answering else {
        return blank(store, None, id, saying, original_unavailable());
    };
    if let (Some(enclosure), Some(enclosing)) = (&mut prefill.enclosure, enclosing) {
        enclosure.images.clone_from(&enclosing.images);
    }
    prefill.body = saying;
    let account = store.account(prefill.account?)?;
    let mut draft = Draft::start(id, &prefill, account);
    draft.left_out.text = enclosing.is_none();
    let (carrying, alert) = match answer {
        Answer::Reply | Answer::ReplyAll => (Carrying::Nothing, enclosing.is_none().then(reply_incomplete)),
        Answer::Forward => {
            draft.left_out.files = original.missing;
            let alert = left_out::forward_alert(&draft.left_out);
            draft.files.clone_from(&original.files);
            (Carrying::Carried(original.files), alert)
        }
    };
    Some((Writing::new(draft, None), carrying, alert))
}

/// What `preparing`, opened for `opened_for`, holds of a reply yet to start, for that to be in Drafts
/// meanwhile: who it goes to, its subject and what the person typed, without what it quotes, which is yet
/// to come, nor the files they attached: it says that it lacks both. None of what a forward or a draft
/// written elsewhere starts from can be left out so.
pub(crate) fn ahead(store: &MailStore, opened_for: Opened, preparing: &Preparing) -> Option<Draft> {
    let Opened::Answer(message, answer @ (Answer::Reply | Answer::ReplyAll)) = opened_for else { return None };
    let (id, saying) = (preparing.draft.clone(), preparing.saying.clone());
    let (mut writing, ..) = answered(store, message, answer, id, Original::default(), saying)?;
    writing.take_up(Field::Body, preparing.ahead.clone());
    let given = preparing.given.iter().filter(|given| given.attaches()).map(Given::name).collect();
    let left_out = LeftOut { text: true, files: Missing::named(given) };
    Some(Draft { enclosure: None, left_out, ..writing.draft })
}

/// The draft written elsewhere `message` is, taken up as draft `id` with what `original` read of
/// it in `version`. Its first save takes that one's place, here and on the server, so it does so only
/// when it holds all of it, and that says no more by then ([`elsewhere`]). A file of it that couldn't be read stays where it is: a copy starts without
/// it, apart from the draft, and says so. When its body can't be read, so does a blank message.
/// What of how it was written goes no further is said before anything is saved: the draft stays as
/// it is until the person changes it.
pub(crate) fn taken_up(
    store: &MailStore,
    message: MessageId,
    id: DraftId,
    version: Option<DraftVersion>,
    original: Original,
) -> Option<Started> {
    let found = store.message(message);
    let account = found.and_then(|found| store.account(found.account));
    let (Some(found), Some(account), Some(Says::Draft(said))) = (found, account, original.says) else {
        return blank(store, found.map(|found| found.account), id, String::new(), draft_unavailable());
    };
    let is_reduced = said.is_reduced;
    let incomplete = left_out::draft_alert(&original.missing);
    let left_out = LeftOut { files: original.missing, ..LeftOut::default() };
    let draft = Draft { left_out, ..Draft::take_up(id, found, account, *said, original.files) };
    let filed = incomplete.is_none().then_some(message);
    let alert = incomplete.or_else(|| is_reduced.then(formatting_not_kept));
    let elsewhere = version.filter(|_| filed.is_some()).map(|version| Elsewhere::new(message, version, draft.clone()));
    let mut writing = Writing::new(draft, filed);
    writing.elsewhere = elsewhere.map(Box::new);
    Some((writing, Carrying::Nothing, alert))
}

/// A message from `account`, else the first account, that says `saying` alone, and `alert` over it;
/// none without an account.
fn blank(store: &MailStore, account: Option<AccountId>, id: DraftId, saying: String, alert: Alert) -> Option<Started> {
    let prefill = Prefill { body: saying, ..Prefill::default() };
    let draft = Draft::start(id, &prefill, writes_from(store, account)?);
    Some((Writing::new(draft, None), Carrying::Nothing, Some(alert)))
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

fn formatting_not_kept() -> Alert {
    Alert::new(
        "Some Formatting Not Kept",
        "This draft was written with formatting Ore can’t edit, such as a table or text of another size. Its words, \
         pictures and files are all here, and the draft in Drafts stays as it was until you change or send this one.",
    )
}

#[cfg(test)]
mod tests;
