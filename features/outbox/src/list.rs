//! The Outbox's list: what it says about what is in it, then a row for each message or draft
//! saying why it hasn't gone and offering what can be done with it.

use ore_core::{Draft, Earlier, MailStore, MailboxRole, Phase, Queued, RefusedDraft, display_subject};
use ore_ui::{format, icons, space};
use rune::{Color, El, Icon, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, popover};

use crate::{Entry, Event, Kind, Listed, OutboxHost, Question, act};

/// What a row's icon shows: its glyph, its tint, and what it says to a screen reader.
type State = (&'static Icon, Color, &'static str);

/// How large the paperclip of a message that carries files is: a mark's, as in the message list.
const CLIP: f32 = 12.0;

/// What the list says before its rows, then the rows, one under another over hairlines.
pub(crate) fn view<H: OutboxHost>(host: &H, waiting: &[Entry<'_>], k: &Kit) -> El {
    let store = host.store();
    let mut rows = col().w_full().px(space::MD - space::XS);
    for (at, entry) in waiting.iter().enumerate() {
        if at > 0 {
            rows = rows.child(el().w_full().h(1.0).fill(k.c.border_muted));
        }
        rows = rows.child(match entry {
            Entry::Message(queued) => message::<H>(store, queued, k),
            Entry::Draft(refused) => draft::<H>(store, *refused, k),
        });
    }
    col().w_full().min_h(0.0).pt(space::XS).child(about(waiting, k)).child(popover::fit_scroll(rows.pb(space::XS)))
}

/// What the entries listed have in common, over the rows.
fn about(waiting: &[Entry<'_>], k: &Kit) -> El {
    let line = text(summary(waiting)).font(k.ty.small).color(k.c.text_muted).wrap();
    col().key("outbox-about").w_full().px(space::MD - space::XS).pb(space::XS).child(line)
}

/// What the entries listed have in common, said once whichever kinds are among them: messages
/// waiting for the person, messages Ore still tries, messages that may have gone, drafts their
/// servers refused, messages scheduled.
pub(crate) fn summary(waiting: &[Entry<'_>]) -> String {
    let has = |kind: Kind| waiting.iter().any(|entry| entry.kind() == kind);
    let trying = has(Kind::Trying);
    let left = match (has(Kind::Unsent), has(Kind::Doubtful)) {
        (true, false) if trying => Some("Messages that weren’t sent"),
        (true, false) => Some("These messages weren’t sent. They"),
        (false, true) if trying => Some("Messages that may not have been sent"),
        (false, true) => Some("Ore can’t find out whether these messages were sent. They"),
        (true, true) => Some("Messages that weren’t sent, or may not have been,"),
        (false, false) => None,
    };
    let messages = match (left, trying) {
        (Some(left), _) => {
            let others = if trying { " Ore keeps trying to send the others." } else { "" };
            Some(format!("{left} wait here until you send them again, change them or discard them.{others}"))
        }
        (None, true) => Some("These messages haven’t gone yet. Ore keeps trying to send them.".to_owned()),
        (None, false) => None,
    };
    let checking = has(Kind::Checking).then_some(
        "When a server doesn’t say whether it took a message, Ore finds out, and sends it again only if it didn’t go.",
    );
    let drafts = has(Kind::Unsaved).then_some(match messages.as_deref().or(checking) {
        Some(_) => "Drafts that couldn’t be saved on the server are kept on this computer until you open or discard them.",
        None => "These drafts couldn’t be saved on the server. They’re kept on this computer until you open or discard them.",
    });
    let scheduled = has(Kind::Scheduled)
        .then_some("Scheduled messages go at their time if Ore is open then, or as soon as it opens after.");
    messages.as_deref().into_iter().chain(checking).chain(drafts).chain(scheduled).collect::<Vec<_>>().join(" ")
}

/// One message: what it is, why it hasn't gone, and its buttons.
fn message<H: OutboxHost>(store: &MailStore, queued: &Queued, k: &Kit) -> El {
    let key = format!("outbox-{}", queued.id.0);
    let state = match queued.phase {
        Phase::Unsent { maybe_sent: true, .. } => (&icons::QUESTION, k.c.warning.icon, "May have been sent"),
        Phase::Unsent { .. } => (&icons::WARNING, k.c.warning.icon, "Not sent"),
        Phase::Scheduled { .. } => (&icons::CLOCK, k.c.icon_muted, "Scheduled"),
        Phase::Settling { .. }
        | Phase::Preparing { earlier: Earlier::Untold(_), .. }
        | Phase::Retrying { earlier: Earlier::Untold(_), .. } => {
            (&icons::CLOCK, k.c.icon_muted, "Checking whether it was sent")
        }
        Phase::Preparing { .. } | Phase::Sending { .. } => (&icons::CLOCK, k.c.icon_muted, "Sending"),
        Phase::Held { .. } | Phase::Retrying { .. } => (&icons::CLOCK, k.c.icon_muted, "Waiting to send"),
    };
    let buttons = message_buttons::<H>(store, queued, &key, k);
    entry(store, &queued.draft, &key, state, why(store, queued, k), buttons, k)
}

/// One draft its server refused: what it is, why, and its buttons.
fn draft<H: OutboxHost>(store: &MailStore, refused: RefusedDraft<'_>, k: &Kit) -> El {
    let key = format!("outbox-draft-{}", refused.message.0);
    let state = (&icons::WARNING, k.c.warning.icon, "Not saved");
    let why = vec![quiet(refused.why.to_owned(), k)];
    let buttons = draft_buttons::<H>(refused, &key, k);
    entry(store, refused.draft, &key, state, why, Some(buttons), k)
}

/// A row of the list keyed `key`: `state`'s icon by the draft's subject, what it carries and who it
/// goes to, then `why` and `buttons` under them.
fn entry(
    store: &MailStore,
    draft: &Draft,
    key: &str,
    (glyph, tint, state): State,
    why: Vec<El>,
    buttons: Option<El>,
    k: &Kit,
) -> El {
    let subject = text(display_subject(&draft.subject).to_owned()).font(k.ty.ui_medium).color(k.c.text_strong);
    let about = row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(subject.truncate().grow(1.0).min_w(0.0))
        .children(carried(draft, key, k));
    let heading = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(about)
        .child(text(details(store, draft)).font(k.ty.small).color(k.c.text_muted).truncate());
    let top = row().w_full().gap(space::SM).child(icon(glyph, 16.0).color(tint).mt(2.0).label(state)).child(heading);
    let body = col().w_full().pl(16.0 + space::SM).gap(space::XS).children(why).children(buttons);
    col().key(key).role("group").w_full().py(space::SM).gap(space::XS).child(top).child(body)
}

/// A paperclip by how large the files the draft carries are together, where it carries any: a large
/// one is what a server most often turns a message down for, and what it is slow to go for.
fn carried(draft: &Draft, key: &str, k: &Kit) -> Option<El> {
    if draft.files.is_empty() {
        return None;
    }
    let count = format::counted(draft.files.len(), "file", "files");
    let size = format::file_size(draft.files.iter().map(|file| file.data.len() as u64).sum());
    let clip = icon(&icons::PAPERCLIP, CLIP).color(k.c.icon_muted).label(count.clone());
    let size = text(size).font(k.ty.small).color(k.c.text_muted);
    Some(row().key(format!("{key}-files")).gap(space::XS).center_y().help(count).child(clip).child(size))
}

/// "To Ploy Srisuk, anan@example.org · from Work": who it goes to, and from which account when
/// there is more than one.
fn details(store: &MailStore, draft: &Draft) -> String {
    let recipients: Vec<String> = [&draft.to, &draft.cc, &draft.bcc]
        .into_iter()
        .flat_map(|field| Draft::addresses(field))
        .map(|address| address.display_name().to_owned())
        .collect();
    let to = if recipients.is_empty() { "No recipients".to_owned() } else { format!("To {}", recipients.join(", ")) };
    match store.account(draft.account) {
        Some(account) if store.accounts().len() > 1 => format!("{to} · from {}", account.title()),
        _ => to,
    }
}

/// Whether Sent would show `queued` had it gone: its account's server keeps a copy of what it sends.
pub(crate) fn keeps_sent(store: &MailStore, queued: &Queued) -> bool {
    store.account(queued.account()).is_none_or(|account| account.provider.keeps_sent())
}

/// Why it hasn't gone, or isn't known to have, and when it is tried again or goes; first, that it may
/// have gone after all in an earlier try.
fn why(store: &MailStore, queued: &Queued, k: &Kit) -> Vec<El> {
    // While it is on its way again, the person has said to send it anyway.
    let warning = (queued.phase.maybe_sent() && queued.phase.takes_requests()).then(|| {
        let said = if keeps_sent(store, queued) {
            "This message may already have been sent. Check Sent before sending it again."
        } else {
            "This message may already have been sent, and its server kept no copy to check. \
             If it arrived, mark it as sent."
        };
        text(said).font(k.ty.small).color(k.c.warning.fg).wrap()
    });
    let stands = match &queued.phase {
        Phase::Unsent { error, .. } => vec![quiet(error.clone(), k)],
        // Due, and not on its way: its account's mail goes one message at a time.
        phase if store.is_going(queued.id, format::now()) && !phase.is_under_way() => {
            vec![quiet("Goes after the message before it.".to_owned(), k)]
        }
        Phase::Retrying { at, error, earlier, .. } => {
            let does = if matches!(earlier, Earlier::Untold(_)) { "Checking" } else { "Trying" };
            vec![quiet(error.clone(), k), quiet(format!("{does} again at {}.", format::time_of_day(*at)), k)]
        }
        Phase::Scheduled { at } => vec![quiet(format!("Sends {}.", format::coming(*at, format::now())), k)],
        Phase::Settling { error, .. } => {
            vec![quiet(error.clone(), k), quiet("Checking whether it was sent…".to_owned(), k)]
        }
        Phase::Preparing { earlier: Earlier::Untold(_), .. } => {
            vec![quiet("Checking whether it was sent…".to_owned(), k)]
        }
        Phase::Held { .. } | Phase::Preparing { .. } | Phase::Sending { .. } => {
            vec![quiet("Sending…".to_owned(), k)]
        }
    };
    warning.into_iter().chain(stands).collect()
}

/// `said`, quietly, over as many lines as it takes.
fn quiet(said: String, k: &Kit) -> El {
    text(said).font(k.ty.small).color(k.c.text_muted).wrap()
}

/// A small button saying `label`.
fn small(label: &str, variant: ButtonVariant) -> Button {
    Button::new(label.to_owned()).variant(variant).control_size(ControlSize::Small)
}

/// The line a row's buttons stand on.
fn line() -> El {
    row().w_full().gap(space::SM).center_y().pt(space::XS)
}

/// What can be done with a message: none while it is on its way, or may have gone and Ore finds out.
fn message_buttons<H: OutboxHost>(store: &MailStore, queued: &Queued, key: &str, k: &Kit) -> Option<El> {
    let id = queued.id;
    let maybe_sent = queued.phase.maybe_sent();
    let goes_next = store.is_going(id, format::now());
    let (again, asks) = match queued.phase {
        Phase::Unsent { maybe_sent: true, .. } | Phase::Retrying { earlier: Earlier::Untold(_), .. } => {
            ("Send Again…", true)
        }
        Phase::Unsent { .. } => ("Send Again", false),
        Phase::Retrying { .. } => ("Try Now", false),
        Phase::Scheduled { .. } => ("Send Now", false),
        Phase::Held { .. } | Phase::Preparing { .. } | Phase::Sending { .. } | Phase::Settling { .. } => return None,
    };
    let mut buttons = line();
    let account = queued.account();
    if maybe_sent && !keeps_sent(store, queued) {
        let mark = small("Mark as Sent", ButtonVariant::Ghost).on_press(move |host: &mut H| {
            host.mark_sent(id);
            crate::refresh(host);
        });
        buttons = buttons.child(mark.build(k).key(format!("{key}-mark-sent")));
    } else if maybe_sent && store.mailbox_with_role(account, MailboxRole::Sent).is_some() {
        buttons = buttons.child(
            small("Show Sent", ButtonVariant::Ghost)
                .on_press(move |host: &mut H| {
                    act(host, Event::Leave);
                    host.show_sent(account);
                })
                .build(k)
                .key(format!("{key}-show-sent")),
        );
    }
    let edit = small("Edit", ButtonVariant::Neutral).on_press(move |host: &mut H| {
        act(host, Event::Leave);
        host.edit_unsent(id);
    });
    let send = small(again, ButtonVariant::Submit).on_press(move |host: &mut H| {
        if asks {
            act(host, Event::Ask(Question::SendAgain(id)));
        } else {
            host.send_now(id);
            crate::refresh(host);
        }
    });
    Some(
        buttons
            .child(el().grow(1.0))
            .child(discard::<H>(Listed::Message(id), key, k))
            .child(edit.build(k).key(format!("{key}-edit")))
            .children((!goes_next).then(|| send.build(k).key(format!("{key}-send")))),
    )
}

/// What can be done with a draft its server refused: open it to change it, or let it go.
fn draft_buttons<H: OutboxHost>(refused: RefusedDraft<'_>, key: &str, k: &Kit) -> El {
    let message = refused.message;
    let open = small("Open", ButtonVariant::Submit).on_press(move |host: &mut H| {
        act(host, Event::Leave);
        host.open_unsaved(message);
    });
    line()
        .child(el().grow(1.0))
        .child(discard::<H>(Listed::Draft(message), key, k))
        .child(open.build(k).key(format!("{key}-open")))
}

/// Discard…, which asks before what is listed goes.
fn discard<H: OutboxHost>(listed: Listed, key: &str, k: &Kit) -> El {
    small("Discard…", ButtonVariant::Ghost)
        .on_press(move |host: &mut H| act(host, Event::Ask(Question::Discard(listed))))
        .build(k)
        .key(format!("{key}-discard"))
}
