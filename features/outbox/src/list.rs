//! The Outbox's list: what it says about the messages in it, then a row for each saying why it
//! hasn't gone and offering what can be done with it.

use ore_core::{Draft, MailStore, MailboxRole, Phase, Queued, display_subject};
use ore_ui::{format, icons, space};
use rune::{El, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, popover};

use crate::{Event, OutboxHost, Question, act, is_unsent};

/// What the list says before its rows, then the rows, one under another over hairlines.
pub(crate) fn view<H: OutboxHost>(host: &H, waiting: &[&Queued], k: &Kit) -> El {
    let store = host.store();
    let mut rows = col().w_full().px(space::MD - space::XS);
    for (at, queued) in waiting.iter().enumerate() {
        if at > 0 {
            rows = rows.child(el().w_full().h(1.0).fill(k.c.border_muted));
        }
        rows = rows.child(message::<H>(store, queued, k));
    }
    col().w_full().min_h(0.0).pt(space::XS).child(about(waiting, k)).child(popover::fit_scroll(rows.pb(space::XS)))
}

/// What the messages listed have in common, over the rows.
fn about(waiting: &[&Queued], k: &Kit) -> El {
    let line = text(summary(waiting)).font(k.ty.small).color(k.c.text_muted).wrap();
    col().key("outbox-about").w_full().px(space::MD - space::XS).pb(space::XS).child(line)
}

/// What the messages listed have in common, said once whichever kinds are among them: those
/// waiting for the person, those Ore still tries, or both.
pub(crate) fn summary(waiting: &[&Queued]) -> &'static str {
    let unsent = waiting.iter().any(|queued| is_unsent(queued));
    let trying = waiting.iter().any(|queued| !is_unsent(queued));
    match (unsent, trying) {
        (true, true) => {
            "Messages that weren’t sent wait here until you send them again, change them or discard them. \
             Ore keeps trying to send the others."
        }
        (true, false) => {
            "These messages weren’t sent. They wait here until you send them again, change them or discard them."
        }
        (false, _) => "These messages haven’t gone yet. Ore keeps trying to send them.",
    }
}

/// One message: what it is, why it hasn't gone, and its buttons.
fn message<H: OutboxHost>(store: &MailStore, queued: &Queued, k: &Kit) -> El {
    let key = format!("outbox-{}", queued.id.0);
    let (glyph, tint, state) = match queued.phase {
        Phase::Unsent { maybe_sent: true, .. } => (&icons::QUESTION, k.c.warning.icon, "May have been sent"),
        Phase::Unsent { .. } => (&icons::WARNING, k.c.warning.icon, "Not sent"),
        _ => (&icons::CLOCK, k.c.icon_muted, "Waiting to send"),
    };
    let heading = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(display_subject(&queued.draft.subject).to_owned())
                .font(k.ty.ui_medium)
                .color(k.c.text_strong)
                .truncate(),
        )
        .child(text(details(store, &queued.draft)).font(k.ty.small).color(k.c.text_muted).truncate());
    let top = row().w_full().gap(space::SM).child(icon(glyph, 16.0).color(tint).mt(2.0).label(state)).child(heading);
    let mut body = col().w_full().pl(16.0 + space::SM).gap(space::XS).children(why(queued, k));
    if let Some(buttons) = buttons::<H>(store, queued, &key, k) {
        body = body.child(buttons);
    }
    col().key(key).role("group").w_full().py(space::SM).gap(space::XS).child(top).child(body)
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

/// Why it hasn't gone, and when it is tried again.
fn why(queued: &Queued, k: &Kit) -> Vec<El> {
    let quiet = |said: String| text(said).font(k.ty.small).color(k.c.text_muted).wrap();
    match &queued.phase {
        Phase::Unsent { maybe_sent: true, .. } => vec![
            text("This message may already have been sent. Check Sent before sending it again.")
                .font(k.ty.small)
                .color(k.c.warning.fg)
                .wrap(),
        ],
        Phase::Unsent { error, .. } => vec![quiet(error.clone())],
        Phase::Retrying { at, error, .. } => {
            vec![quiet(error.clone()), quiet(format!("Trying again at {}.", format::time_of_day(*at)))]
        }
        Phase::Sending { .. } | Phase::Held { .. } => vec![quiet("Sending…".to_owned())],
    }
}

/// What can be done with it: none while it is on its way.
fn buttons<H: OutboxHost>(store: &MailStore, queued: &Queued, key: &str, k: &Kit) -> Option<El> {
    let id = queued.id;
    let (again, asks) = match queued.phase {
        Phase::Unsent { maybe_sent, .. } => (if maybe_sent { "Send Again…" } else { "Send Again" }, maybe_sent),
        Phase::Retrying { .. } => ("Try Now", false),
        Phase::Sending { .. } | Phase::Held { .. } => return None,
    };
    let small = |label: &str, variant: ButtonVariant| {
        Button::new(label.to_owned()).variant(variant).control_size(ControlSize::Small)
    };
    let mut line = row().w_full().gap(space::SM).center_y().pt(space::XS);
    let maybe_sent = matches!(queued.phase, Phase::Unsent { maybe_sent: true, .. });
    let account = queued.account();
    if maybe_sent && store.mailbox_with_role(account, MailboxRole::Sent).is_some() {
        line = line.child(
            small("Show Sent", ButtonVariant::Ghost)
                .on_press(move |host: &mut H| {
                    act(host, Event::Leave);
                    host.show_sent(account);
                })
                .build(k)
                .key(format!("{key}-show-sent")),
        );
    }
    let send = small(again, ButtonVariant::Submit).on_press(move |host: &mut H| {
        if asks {
            act(host, Event::Ask(Question::SendAgain(id)));
        } else {
            host.send_now(id);
            crate::refresh(host);
        }
    });
    let buttons = line
        .child(el().grow(1.0))
        .child(
            small("Discard…", ButtonVariant::Ghost)
                .on_press(move |host: &mut H| act(host, Event::Ask(Question::Discard(id))))
                .build(k)
                .key(format!("{key}-discard")),
        )
        .child(
            small("Edit", ButtonVariant::Neutral)
                .on_press(move |host: &mut H| {
                    act(host, Event::Leave);
                    host.edit_unsent(id);
                })
                .build(k)
                .key(format!("{key}-edit")),
        )
        .child(send.build(k).key(format!("{key}-send")));
    Some(buttons)
}
