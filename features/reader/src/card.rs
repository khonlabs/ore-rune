//! One message of a conversation: in full, or as a line to open it up by. Both start with the
//! same header (who sent it, and when), so opening a message up only adds what it says beneath,
//! and the header's chevron turns over rather than being replaced.

use std::f32::consts::PI;
use std::hash::Hash;

use ore_core::adding::Reconnection;
use ore_core::{Account, Address, Attachment, Document, Message, MessageId, ServerError};
use ore_page::{Amount, Room};
use ore_ui::face::{self, Logo};
use ore_ui::prose::{self, TextScale};
use ore_ui::{Scheme, format, icons, space, surface, widgets};
use rune::{El, Span, Transition, col, el, icon, memo, row, text};
use rune_kit::{Button, Callout, ControlSize, IconButton, IconButtonVariant, Kit, Loader};

use crate::{
    Fold, ReaderHost, Reading, answer, blocking, body, conversation, files, invitation, menu, scheduled, summary,
    translation, unsubscribing, web_page,
};

/// Seconds a body takes to come before a loader says it is coming: one from the disk never does,
/// one from its server mostly does.
const LOADER_AFTER: f32 = 0.5;

/// `message` as `fold` has it. Most of a long conversation is folded to lines, and each of those stays as
/// it was drawn until it says something else.
pub(crate) fn view<H: ReaderHost>(host: &H, message: &Message, fold: Fold, scheme: &Scheme) -> El {
    if fold != Fold::Closed {
        return card(host, message, fold, scheme);
    }
    memo(key(message.id), folded_from(host, message, scheme), || card(host, message, fold, scheme))
}

/// What the card of `message` goes by, folded or open.
fn key(message: MessageId) -> String {
    format!("reader-message-{}", message.0)
}

/// All a message folded to a line is drawn from: while none of it changes, a drawing of it is as good as
/// a new one.
fn folded_from<H: ReaderHost>(host: &H, message: &Message, scheme: &Scheme) -> impl Hash {
    let starts = translation::first_words(host, message.id);
    let goes = scheduled::time(host, message).map(|at| format::coming(at, format::now()));
    let says = (&message.from, starts, &message.preview, format::long_date(message.received), goes);
    let marked = (message.is_read(), message.has_files(), Logo(host.logo(&message.from.email)));
    (says, marked, scheme)
}

/// `message` as `fold` has it: its header, and, unless it is closed, what it says and its files.
///
/// Each is a card of its own on the page: a conversation reads as the messages it is made of,
/// one after another, and the open one stands a step lighter than those folded to a line.
fn card<H: ReaderHost>(host: &H, message: &Message, fold: Fold, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let card = col().key(key(message.id)).w_full().padding(space::SM).child(header(host, message, fold, scheme));
    if fold == Fold::Closed {
        surface::tile(k, card)
    } else {
        surface::card(k, card.child(content(host, message, scheme)))
    }
}

/// Who sent `message` and when, beside their avatar, then who it went to; closed, the start of
/// what it says in their place, translated where its translation shows. For every message but the open one, pressing it opens it up or
/// closes it, and so does its chevron, the button assistive technology and the keyboard reach.
fn header<H: ReaderHost>(host: &H, message: &Message, fold: Fold, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let mut lines = col().grow(1.0).min_w(0.0).gap(space::XS).child(sender_line(host, message, fold, scheme));
    if fold == Fold::Closed {
        // In the person's language where its translation shows, as it reads opened up.
        let starts = translation::first_words(host, message.id).unwrap_or_else(|| message.preview.clone());
        if !starts.is_empty() {
            lines = lines.child(text(starts).font(k.ty.small).color(k.c.text_muted).truncate());
        }
    } else {
        lines = lines.children(addresses(message, k));
    }
    let id = message.id;
    let header = row()
        .key(format!("reader-message-{}-header", id.0))
        .w_full()
        .gap(space::MD)
        .padding(space::SM)
        .radius(k.radius.md)
        .child(crate::face(host, message, face::SIZE, scheme).key(format!("reader-message-{}-face", id.0)))
        .child(lines);
    if fold == Fold::Open {
        header
    } else {
        k.interactive(header.on_press(move |host: &mut H| conversation::turn(host, id)))
    }
}

/// The least room the sender's name and address keep beside when the message came and its
/// buttons: in less, those go to a line of their own under the name.
const NAME_ROOM: f32 = 15.0 * space::GRID;

/// How much more readily the sender's address gives way than their name: the name goes short only
/// once the address has gone.
const ADDRESS_YIELDS: f32 = 100.0;

/// The sender's name and address, then when it came, or goes while it is scheduled, the button that
/// answers it (or goes on with it, a draft) and its More button while it shows in full, and the
/// chevron. Closed, it also marks a message still unread, and one that has files. Whatever else is
/// done with it alone (answering everyone, forwarding it, summing it up, translating it) is under
/// More.
///
/// Nothing goes past a header [`NAME_ROOM`] wide or wider, as every reader Ore draws is: the name
/// and address take the room the rest leaves them, at least `NAME_ROOM`; with less, when it came
/// and the buttons wrap under the name, and where even they don't fit across, the buttons wrap
/// under when it came.
fn sender_line<H: ReaderHost>(host: &H, message: &Message, fold: Fold, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let id = message.id;
    let from = &message.from;
    let (date, when) = match scheduled::time(host, message) {
        Some(at) => {
            let goes = format!("Scheduled for {}", format::coming(at, format::now()));
            let mark = scheduled::mark(goes.clone(), k).key(format!("reader-message-{}-scheduled", id.0));
            (goes, mark)
        }
        None => {
            let came = format::long_date(message.received);
            (came.clone(), text(came).font(k.ty.small).color(c.text_muted))
        }
    };

    // At least NAME_ROOM, which is what it takes on a line beside the rest: Rune's `grow` starts
    // it from nothing (CSS `flex: 1`), so a width of its own would not hold.
    let mut who = row().grow(1.0).min_w(NAME_ROOM).gap(space::SM).center_y();
    if fold == Fold::Closed && !message.is_read() {
        who = who
            .child(widgets::unread_dot(scheme.signal).key(format!("reader-message-{}-unread", id.0)).label("Unread"));
    }
    let name = text(from.display_name().to_owned())
        .key(format!("reader-message-{}-sender", id.0))
        .font(k.ty.ui_medium)
        .color(c.text_base)
        .truncate()
        .shrink();
    who = who.child(widgets::selectable(k, name));
    if let Some(email) = shown_email(from) {
        let email = text(email).font(k.ty.small).color(c.text_muted).truncate().shrink_by(ADDRESS_YIELDS);
        who = who.child(widgets::selectable(k, email));
    }
    if fold != Fold::Closed {
        who = who.children(unsubscribing::button::<H>(host, id, k));
    }

    let mut rest = row().shrink().flex_wrap().gaps(space::XS, space::SM).center_y();
    if fold == Fold::Closed && message.has_files() {
        rest = rest.child(icon(&icons::PAPERCLIP, 14.0).color(c.icon_muted).label("Has files"));
    }
    rest = rest.child(when);
    if fold != Fold::Closed {
        rest = rest
            .children(answer::first::<H>(host, id, from.display_name(), k))
            .child(menu::more_button::<H>(host, id, k));
    }
    if fold != Fold::Open {
        rest = rest.child(chevron::<H>(id, fold, &format!("Message from {}, {date}", from.display_name()), k));
    }
    row().w_full().flex_wrap().gaps(space::XS, space::SM).center_y().child(who).child(rest)
}

/// The button that opens up or closes message `id`: a chevron, turning over between the two so
/// it reads as one control changing state. `name` names the message to assistive technology.
fn chevron<H: ReaderHost>(id: MessageId, fold: Fold, name: &str, k: &Kit) -> El {
    let opened = fold == Fold::OpenedUp;
    let turned = if opened { PI } else { 0.0 };
    let glyph = k.glyph.chevron_down;
    IconButton::from_el_with(move |ink| icon(glyph, 16.0).color(ink).rotate(turned))
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(name)
        .help(if opened { "Collapse" } else { "Expand" })
        .on_press(move |host: &mut H| conversation::turn(host, id))
        .build(k)
        .key(format!("reader-message-{}-turn", id.0))
        .expanded(opened)
}

/// The address beside a name, in angle brackets as mail writes it; none when the name is the
/// address, as it is for a sender who gave no name.
pub(crate) fn shown_email(person: &Address) -> Option<String> {
    (!person.is(person.display_name())).then(|| format!("<{}>", person.email))
}

/// Who `message` went to, a row each for To, Cc, Bcc (known for mail sent from here) and
/// Reply-To where replies go elsewhere than the sender; none when it names no one, as mail sent
/// to Bcc alone does. Every address shows: whether to reply to all turns on who they are.
pub(crate) fn addresses(message: &Message, k: &Kit) -> Vec<El> {
    let replies_elsewhere = match &message.reply_to[..] {
        [] => false,
        [only] => !only.is(&message.from.email),
        _ => true,
    };
    [
        ("To", &message.to[..]),
        ("Cc", &message.cc[..]),
        ("Bcc", &message.bcc[..]),
        ("Reply-To", if replies_elsewhere { &message.reply_to[..] } else { &[] }),
    ]
    .into_iter()
    .filter(|(_, people)| !people.is_empty())
    .map(|(label, people)| address_row(label, people, k))
    .collect()
}

/// "To  Nok Chaiyo <nok@ore.example>, Ploy Srisuk <ploy@ore.example>": the names in the text's
/// colour and the addresses quieter, wrapping under each other beside the label.
fn address_row(label: &str, people: &[Address], k: &Kit) -> El {
    let mut line = String::new();
    let mut quiet = Vec::new();
    for (i, person) in people.iter().enumerate() {
        if i > 0 {
            line.push_str(", ");
        }
        match shown_email(person) {
            Some(email) => {
                line.push_str(person.display_name());
                line.push(' ');
                quiet.push(Span::new(line.len(), line.len() + email.len()).color(k.c.text_muted));
                line.push_str(&email);
            }
            None => line.push_str(&person.email),
        }
    }
    let people = text(line).spans(quiet).font(k.ty.small).color(k.c.text_base).wrap().grow(1.0).min_w(0.0);
    row()
        .w_full()
        .gap(space::SM)
        .child(text(label.to_owned()).font(k.ty.small).color(k.c.text_muted))
        .child(widgets::selectable(k, people))
}

/// What `message` says and the files it came with, under its header, that it waits to be sent above
/// them.
fn content<H: ReaderHost>(host: &H, message: &Message, scheme: &Scheme) -> El {
    let over = col().w_full().padding(space::SM).gap(space::MD).children(scheduled::banner(host, message, scheme));
    said(host, message, over, files::Room::CARD, scheme, |document| {
        let drawn = || body::view(host, message.id, document, Amount::Fresh, Room::Across, scheme);
        let in_web_view = host.renderer().in_web_view(document);
        vec![if in_web_view { web_page::view(host, message.id, document, drawn, scheme) } else { drawn() }]
    })
}

/// Adds to `over` what `message` says and the files it came with, and above them all that is asked
/// or told of it: that its sender is blocked, the invitation it carries, its summary, and its
/// translation, which stands in place of its own words once the person asked for it. `page` draws
/// those, once they are read.
pub(crate) fn said<H: ReaderHost>(
    host: &H,
    message: &Message,
    over: El,
    files: files::Room,
    scheme: &Scheme,
    page: impl FnOnce(&Document) -> Vec<El>,
) -> El {
    let (id, k) = (message.id, &scheme.kit);
    let translated = translation::shown(host, id).map(|said| translation::view(id, said, host.text_scale(), k));
    // Without a body to read, its first lines stand in for it.
    let preview = || preview(message, host.text_scale(), scheme);
    let over = over
        .children(blocking::banner(host, message, scheme))
        .children(host.invitation(id).map(|invited| invitation::card::<H>(id, invited, scheme)))
        .children(summary::of_message(host, id, k))
        .children(translation::line(host, id, k));
    let content = match (host.reading(id), translated) {
        (Reading::Pending, _) => over.child(loading(id, scheme)),
        (Reading::Failed(why), translated) => {
            over.child(download_failed(host, message, why, scheme)).child(translated.unwrap_or_else(preview))
        }
        (Reading::Read(_) | Reading::Unavailable, Some(translated)) => over.child(translated),
        (Reading::Read(document), None) => {
            let withheld = document.has_remote_images() && !crate::loads_remote_images(host, id);
            let locked = document.is_empty() && message.attachments.listed().iter().any(Attachment::is_encryption);
            over.children(withheld.then(|| remote_images_withheld::<H>(id, scheme)))
                .children(locked.then(|| encrypted(id, k)))
                .children(page(document))
        }
        (Reading::Unavailable, None) => over.child(preview()),
    };
    content.children(files::view(host, message, files, scheme))
}

/// The start of what `message` says, where its body can't be had, as large as the body would be.
fn preview(message: &Message, scale: TextScale, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let preview = text(message.preview.clone())
        .key(format!("reader-preview-{}", message.id.0))
        .font(prose::body(k, scale))
        .color(k.c.text_muted)
        .wrap();
    widgets::selectable(k, preview)
}

/// That `message`'s body is coming, once it takes long enough to notice.
fn loading(message: MessageId, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let loader = Loader::new().size(space::MD).color(k.c.icon_faint).build(k);
    el().key(format!("reader-loading-{}", message.0))
        .child(loader)
        .transition(Transition::opacity())
        .enter_delay(LOADER_AFTER)
}

/// Why `message`'s server couldn't give its body, and the way to have it after all: Reconnect…
/// when the server no longer lets its account in, which asking again can't change, and the
/// account signs in with something Ore keeps; none when it never will be given (it is gone, or
/// larger than Ore reads); Try Again otherwise. Once the account signs in again, the body comes on
/// its own.
fn download_failed<H: ReaderHost>(host: &H, message: &Message, why: &ServerError, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let id = message.id;
    let reconnects = |account: &&Account| why.wants_sign_in() && Reconnection::of(account).is_some();
    let failed = Callout::warning();
    let failed = match host.store().account(message.account).filter(reconnects) {
        Some(account) => {
            let said = format!("Couldn’t download this message. {why} Reconnect {} to read it.", account.email);
            let account = account.id;
            let reconnect = Button::new("Reconnect…")
                .control_size(ControlSize::Small)
                .on_press(move |host: &mut H| host.reconnect(account))
                .build(k)
                .key(format!("reader-reconnect-{}", id.0));
            failed.description(said).trailing(reconnect)
        }
        None if matches!(why, ServerError::Refused(_)) => {
            failed.description(format!("Couldn’t download this message. {why}"))
        }
        None => {
            let again = Button::new("Try Again")
                .control_size(ControlSize::Small)
                .on_press(move |host: &mut H| host.download_again(id))
                .build(k)
                .key(format!("reader-download-again-{}", id.0));
            failed.description(format!("Couldn’t download this message. {why}")).trailing(again)
        }
    };
    failed.build(k).key(format!("reader-download-failed-{}", id.0))
}

/// Why `message`'s pictures from the web don't show, and the button that loads them.
fn remote_images_withheld<H: ReaderHost>(message: MessageId, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let load = Button::new("Load Images")
        .control_size(ControlSize::Small)
        .on_press(move |host: &mut H| host.reader_mut().load_remote_images(message))
        .build(k)
        .key(format!("reader-load-images-{}", message.0));
    Callout::neutral()
        .icon(k.glyph.eye_off)
        .description("Images from the web are hidden, so the sender can’t tell when you read this.")
        .trailing(load)
        .build(k)
        .key(format!("reader-remote-images-{}", message.0))
}

/// That what `message` says is encrypted, where nothing of it can be read.
fn encrypted(message: MessageId, k: &Kit) -> El {
    Callout::neutral()
        .description("This message is encrypted, and Ore can’t decrypt it.")
        .build(k)
        .key(format!("reader-encrypted-{}", message.0))
}

#[cfg(test)]
mod tests;
