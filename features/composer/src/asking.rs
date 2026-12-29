//! What a composer asks of the person, one thing at a time, over the window while it is in front:
//! what it offers in a menu built with the button that opens it ([`InMenu`]), any time to come to
//! send it at, where a link goes, whether to throw the draft away, close a message kept nowhere or
//! before its files have come, whether to go on waiting for what one sent needs to go, whether to go on
//! with one whose draft was dealt with elsewhere, whether to send one that might not be what they meant,
//! whether to open a file that could harm them, and what they have to know. A minimized composer's question waits until it is in front
//! again, and what there is to tell the person waits for what they are being asked ([`Questions`]).

use std::borrow::Cow;
use std::collections::VecDeque;

use ore_core::file_risk::FileRisk;
use ore_core::{Doubt, Draft, LimitSetBy, MessageLimit, OutgoingAttachment};
use ore_ui::widgets::{self, Answer};
use ore_ui::{Scheme, format, space};
use rune::{El, TextEdit, Tx, row};
use rune_kit::{Button, ButtonVariant, DateTimeFieldState, Dialog};

use crate::dock::ComposerId;
use crate::files::opening;
use crate::following::go_on_anyway;
use crate::leaving::{Going, close_as_is, go_anyway, let_go};
use crate::writing::Field;
use crate::{ComposerHost, discard, left_out, link, scheduling};

mod waiting;

#[derive(Clone, Debug)]
pub(crate) enum Asking {
    /// This menu of the composer's is open.
    InMenu(InMenu),
    /// Where a link goes, typed here.
    Link(Box<TextEdit>),
    /// When to send it, any time to come: as far as the field holding it reads.
    PickTime(DateTimeFieldState),
    /// Whether to send a message that might not be what the person meant to send, as `going` says: for
    /// `doubt`, after what they were asked of it and `accepted` as they sent it.
    SendAnyway { doubt: Doubt, accepted: Vec<Doubt>, going: Going },
    /// Whether to go on waiting for what is still on its way, files or the message it replies to, before it
    /// goes as `going` says: it does once that has come
    /// ([`go_on_leaving`](crate::leaving::go_on_leaving)), unless the person calls it off.
    OnceReady { going: Going },
    /// Whether to throw the draft away.
    Discard,
    /// Whether to close a message kept nowhere: its account has no Drafts, or is gone with no other
    /// left.
    Close,
    /// Whether to close a message whose files are still on their way, keeping it without them.
    CloseWithoutFiles,
    /// Whether to go on with a message whose draft left Drafts by other hands: sent, deleted or
    /// changed elsewhere.
    Left,
    /// Whether to open `file`, attached to the message, though `risk` says how that could harm the person.
    OpenFile { file: OutgoingAttachment, risk: FileRisk },
    /// Something the person has to know.
    Alert(Alert),
}

/// What a composer asks in a menu, its button's press opening it and closing it again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InMenu {
    /// Where it goes from: From, opened while the person was `typing` or not.
    From { typing: bool },
    /// How it answers: Reply, Reply All or Forward.
    Answering,
    /// When to send it later: Schedule Send.
    Schedule,
    /// What colour to give text: Text Colour.
    Colour,
}

/// Something to read under its title: why a message can't be sent, or what it started without.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Alert {
    pub(crate) title: String,
    pub(crate) message: String,
    /// The field to put right, which takes the keyboard once it is read.
    pub(crate) then: Option<Field>,
}

impl Alert {
    pub(crate) fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self { title: title.into(), message: message.into(), then: None }
    }
}

/// What a composer asks now, and what it has to tell after. What the person was asked, or was typing
/// an answer to, is never taken from under them by what comes meanwhile, a file that couldn't be
/// attached say: it is told once they have answered.
#[derive(Debug, Default)]
pub(crate) struct Questions {
    asked: Option<Asking>,
    /// What there is to tell, first first: nothing, while nothing is asked.
    waiting: VecDeque<Alert>,
}

impl Questions {
    /// What is asked now.
    pub(crate) fn asked(&self) -> Option<&Asking> {
        self.asked.as_ref()
    }

    pub(crate) fn asked_mut(&mut self) -> Option<&mut Asking> {
        self.asked.as_mut()
    }

    /// Asks `asking` now, in place of what is asked: the person turned to it. An alert they haven't
    /// read yet is told after.
    pub(crate) fn ask(&mut self, asking: Asking) {
        if let Some(Asking::Alert(unread)) = self.asked.replace(asking) {
            self.waiting.push_front(unread);
        }
    }

    /// Tells the person `alert`: now, or once what is asked is answered.
    pub(crate) fn tell(&mut self, alert: Alert) {
        match self.asked {
            None => self.asked = Some(Asking::Alert(alert)),
            Some(_) => self.waiting.push_back(alert),
        }
    }

    /// Tells the person `alert`, in place of one under its title they haven't read yet: how things stood
    /// then is no news any more.
    pub(crate) fn tell_anew(&mut self, alert: Alert) {
        let shown = self.asked.as_mut().and_then(|asked| match asked {
            Asking::Alert(shown) => Some(shown),
            _ => None,
        });
        match shown.into_iter().chain(&mut self.waiting).find(|unread| unread.title == alert.title) {
            Some(unread) => *unread = alert,
            None => self.tell(alert),
        }
    }

    /// What is asked is answered, or asked no more: what it was. The next thing there is to tell takes
    /// its place.
    pub(crate) fn settle(&mut self) -> Option<Asking> {
        std::mem::replace(&mut self.asked, self.waiting.pop_front().map(Asking::Alert))
    }

    /// Whether there is anything to tell the person that they are yet to read.
    pub(crate) fn is_telling(&self) -> bool {
        matches!(self.asked, Some(Asking::Alert(_))) || !self.waiting.is_empty()
    }
}

/// The question of the composer in front, as a dialog over the window.
pub(crate) fn overlays<H: ComposerHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let Some(id) = host.dock().front() else { return };
    match host.dock().composer(id).and_then(|composer| composer.questions.asked()) {
        Some(Asking::Discard) => {
            confirm::<H>(id, &DISCARD, |host, id, _| discard(host, id), stop_asking, scheme, layer)
        }
        Some(Asking::Close) => confirm::<H>(id, &CLOSE, |host, id, _| discard(host, id), stop_asking, scheme, layer),
        Some(Asking::CloseWithoutFiles) => {
            let close = |host: &mut H, id: ComposerId, _: &mut Tx| close_as_is(host, id);
            confirm(id, &CLOSE_WITHOUT_FILES, close, stop_asking, scheme, layer);
        }
        Some(Asking::Left) => confirm::<H>(id, &LEFT, |host, id, _| let_go(host, id), go_on_anyway, scheme, layer),
        Some(Asking::OpenFile { file, risk }) => {
            confirm::<H>(id, &opening::question(file, *risk), opening::go_ahead, stop_asking, scheme, layer);
        }
        Some(Asking::Alert(said)) => alert::<H>(id, said, scheme, layer),
        Some(Asking::SendAnyway { doubt, going, .. }) => send_anyway(host, id, doubt, *going, scheme, layer),
        Some(Asking::OnceReady { going }) => waiting::once_ready(host, id, *going, scheme, layer),
        Some(Asking::PickTime(when)) => scheduling::dialog::<H>(id, when, &scheme.kit, layer),
        Some(Asking::Link(address)) => {
            if let Some(writing) = host.dock().writing(id) {
                link::dialog::<H>(id, address, writing.edit(Field::Body), &scheme.kit, layer);
            }
        }
        Some(Asking::InMenu(_)) | None => {}
    }
}

/// A question whose yes has no way back, something of the message lost by it say: leaving things as they
/// are is the default.
pub(crate) struct Confirm {
    /// The dialog's key, after its composer's.
    pub(crate) key: &'static str,
    pub(crate) title: &'static str,
    pub(crate) said: Cow<'static, str>,
    /// What the button that goes ahead says.
    pub(crate) act: &'static str,
    /// What the button that leaves things as they are says.
    pub(crate) keep: &'static str,
}

const DISCARD: Confirm = Confirm {
    key: "discard",
    title: "Discard this draft?",
    said: Cow::Borrowed("The message is deleted here and from the server’s Drafts."),
    act: "Discard Draft",
    keep: "Cancel",
};

const CLOSE: Confirm = Confirm {
    key: "close",
    title: "Close this message?",
    said: Cow::Borrowed("There’s nowhere to keep it as a draft, so it can’t be recovered."),
    act: "Close Message",
    keep: "Cancel",
};

const CLOSE_WITHOUT_FILES: Confirm = Confirm {
    key: "close-without-files",
    title: "Close without the files?",
    said: Cow::Borrowed("They’re still being attached. The draft is kept without them."),
    act: "Close Anyway",
    keep: "Cancel",
};

const LEFT: Confirm = Confirm {
    key: "left",
    title: "This draft is no longer in Drafts",
    said: Cow::Borrowed(
        "It was deleted, or sent or changed somewhere else, such as on your phone. Keep writing to save what’s here in \
         Drafts again.",
    ),
    act: "Close Message",
    keep: "Keep Writing",
};

/// `asked` of composer `id` as a dialog over the window: `go_ahead` does it, and `stay` leaves things as
/// they are, as closing the dialog does.
fn confirm<H: ComposerHost>(
    id: ComposerId,
    asked: &Confirm,
    go_ahead: fn(&mut H, ComposerId, &mut Tx),
    stay: fn(&mut H, ComposerId),
    scheme: &Scheme,
    layer: &mut Vec<El>,
) {
    let k = &scheme.kit;
    widgets::Confirm {
        key: &id.key(asked.key),
        title: asked.title.to_owned(),
        body: Some(widgets::dialog_text(k, asked.said.clone())),
        go: Answer { says: asked.act, key: &id.key(&format!("{}-confirm", asked.key)), variant: ButtonVariant::Danger },
        stay: Answer {
            says: asked.keep,
            key: &id.key(&format!("{}-cancel", asked.key)),
            variant: ButtonVariant::Submit,
        },
        stay_first: false,
    }
    .build(
        k,
        move |host: &mut H, tx: &mut Tx| go_ahead(host, id, tx),
        move |host: &mut H, _: &mut Tx| stay(host, id),
        layer,
    );
}

/// Whether to send a message that might not be what the person meant, as Gmail asks: going ahead
/// sends it as `going` says, Cancel goes back to it. Going ahead is the default where what may be missing is
/// the person's own to leave out; and Cancel for a message that would come back, lack what it was to have,
/// or go twice.
fn send_anyway<H: ComposerHost>(
    host: &H,
    id: ComposerId,
    doubt: &Doubt,
    going: Going,
    scheme: &Scheme,
    layer: &mut Vec<El>,
) {
    let k = &scheme.kit;
    let Some(draft) = host.dock().writing(id).map(|writing| &writing.draft) else { return };
    let (title, message) = match doubt {
        Doubt::MaybeSent => ("Send this message again?", maybe_sent(host, draft).to_owned()),
        Doubt::Incomplete(left_out) => left_out::question(draft, left_out),
        Doubt::TooLarge(limit) => ("Send a message this large?", too_large(host, draft, limit)),
        Doubt::Empty => {
            ("Send without a subject or text?", "This message has no subject and nothing written in it.".to_owned())
        }
        Doubt::NoFiles { said } => (
            "Did you mean to attach files?",
            format!("You wrote “{said}” in your message, but there are no files attached."),
        ),
    };
    let go_ahead = Button::new(going.as_of(format::now()).anyway()).on_press(move |host: &mut H| go_anyway(host, id));
    let cancel = Button::new("Cancel").on_press(move |host: &mut H| stop_asking(host, id));
    let (go_ahead_key, cancel_key) = (id.key("send-anyway-confirm"), id.key("send-anyway-cancel"));
    let by_default = |button: Button, key: String| {
        button.variant(ButtonVariant::Submit).build(k).key(key).default_button().autofocus()
    };
    let (go_ahead, cancel) = match doubt {
        Doubt::MaybeSent | Doubt::Incomplete(_) | Doubt::TooLarge(_) => {
            (go_ahead.build(k).key(go_ahead_key), by_default(cancel, cancel_key))
        }
        Doubt::Empty | Doubt::NoFiles { .. } => (by_default(go_ahead, go_ahead_key), cancel.build(k).key(cancel_key)),
    };
    Dialog::new(id.key("send-anyway"), title)
        .child(widgets::dialog_text(k, message))
        .footer(row().gap(space::SM).child(go_ahead).child(cancel))
        .fit()
        .open(true)
        .on_close(move |host: &mut H| stop_asking(host, id))
        .build(k, layer);
}

/// What is known of whether `draft` went before the person took it out of the Outbox to change it.
fn maybe_sent<H: ComposerHost>(host: &H, draft: &Draft) -> &'static str {
    if host.store().sent_before(draft).is_some() {
        "It was sent already, as it was before you edited it: that copy is in Sent. Whoever it’s to would get both."
    } else {
        "It may have been sent already, as it was before you edited it: its server never answered, and no copy has \
         turned up in Sent. Whoever it’s to could get both."
    }
}

/// Why `draft`, past `limit`, may come back, and what to do instead.
fn too_large<H: ComposerHost>(host: &H, draft: &Draft, limit: &MessageLimit) -> String {
    let service = host.store().account(draft.account).map_or("the server", |account| account.provider.name());
    let (size, most) = (format::file_size(draft.files_size()), format::file_size(limit.files));
    match limit.set_by {
        LimitSetBy::Service => format!(
            "Its files come to {size}, and {service} takes {most} in one message, so it would come back. Send fewer \
             files, or a link to them."
        ),
        LimitSetBy::Administrator => format!(
            "Its files come to {size}. {service} takes {most} in one message unless your organization allows more, so \
             it may come back."
        ),
    }
}

fn alert<H: ComposerHost>(id: ComposerId, said: &Alert, scheme: &Scheme, layer: &mut Vec<El>) {
    let k = &scheme.kit;
    let ok = Button::new("OK")
        .variant(ButtonVariant::Submit)
        .on_press(move |host: &mut H| answer_alert(host, id))
        .build(k)
        .key(id.key("alert-ok"))
        .default_button()
        .autofocus();
    Dialog::new(id.key("alert"), said.title.clone())
        .child(widgets::dialog_text(k, said.message.clone()))
        .footer(row().child(ok))
        .fit()
        .open(true)
        .on_close(move |host: &mut H| answer_alert(host, id))
        .build(k, layer);
}

/// The person read the alert: it goes, and the field it was about takes the keyboard.
fn answer_alert<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let Some(composer) = host.dock_mut().composer_mut(id) else { return };
    if let Some(Asking::Alert(Alert { then: Some(field), .. })) = composer.questions.settle()
        && let Some(writing) = composer.writing_mut()
    {
        writing.focus(field);
    }
}

/// What composer `id` asks is answered, or asked no more: it tells the person what waited for that.
pub(crate) fn stop_asking<H: ComposerHost>(host: &mut H, id: ComposerId) {
    if let Some(composer) = host.dock_mut().composer_mut(id) {
        composer.questions.settle();
    }
}

/// Has composer `id` ask `asking` now ([`Questions::ask`]).
pub(crate) fn ask<H: ComposerHost>(host: &mut H, id: ComposerId, asking: Asking) {
    if let Some(composer) = host.dock_mut().composer_mut(id) {
        composer.questions.ask(asking);
    }
}

/// Whether composer `id` has `menu` open.
pub(crate) fn has_open<H: ComposerHost>(host: &H, id: ComposerId, menu: InMenu) -> bool {
    let asked = host.dock().composer(id).and_then(|composer| composer.questions.asked());
    matches!(asked, Some(Asking::InMenu(open)) if *open == menu)
}

/// Opens `menu` of composer `id`, or closes it.
pub(crate) fn toggle<H: ComposerHost>(host: &mut H, id: ComposerId, menu: InMenu) {
    if has_open(host, id, menu) { stop_asking(host, id) } else { ask(host, id, Asking::InMenu(menu)) }
}

/// Has composer `id` tell the person `alert`, in place of what it had to tell of the same before
/// ([`Questions::tell_anew`]).
pub(crate) fn tell_anew<H: ComposerHost>(host: &mut H, id: ComposerId, alert: Alert) {
    if let Some(composer) = host.dock_mut().composer_mut(id) {
        composer.questions.tell_anew(alert);
    }
}

/// Has composer `id` tell the person `alert`, once it asks nothing else ([`Questions::tell`]).
pub(crate) fn tell<H: ComposerHost>(host: &mut H, id: ComposerId, alert: Alert) {
    if let Some(composer) = host.dock_mut().composer_mut(id) {
        composer.questions.tell(alert);
    }
}

#[cfg(test)]
mod tests;
