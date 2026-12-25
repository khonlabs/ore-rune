//! That a message the person sent goes by itself once what it waits for has come: its files, or the message
//! it replies to. While quitting waits for it too, what quitting now would do is said, with a way to do that.

use ore_ui::widgets::{self, Answer, Confirm};
use ore_ui::{Scheme, space};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog};

use super::stop_asking;
use crate::dock::ComposerId;
use crate::leaving::Going;
use crate::quitting::{self, Quitting};
use crate::ready::NotYet;
use crate::{ComposerHost, following};

/// That composer `id`'s message goes as `going` says once what it waits for has come: Cancel, or closing
/// this, goes back to it instead.
pub(super) fn once_ready<H: ComposerHost>(
    host: &H,
    id: ComposerId,
    going: Going,
    scheme: &Scheme,
    layer: &mut Vec<El>,
) {
    let k = &scheme.kit;
    let awaits_original = host.dock().ready(id) == Err(NotYet::OriginalComing);
    if host.dock().quitting == Quitting::Sending(id) {
        return before_quitting(host, id, awaits_original, going, scheme, layer);
    }
    let (title, says) = match (awaits_original, going) {
        (true, Going::Now) => ("Opening the original message…", "Your reply goes once it’s here."),
        (true, Going::At(_)) => ("Opening the original message…", "Your reply is scheduled once it’s here."),
        (false, Going::Now) => ("Attaching files…", "Your message goes once they’re attached."),
        (false, Going::At(_)) => ("Attaching files…", "Your message is scheduled once they’re attached."),
    };
    let cancel = Button::new("Cancel")
        .on_press(move |host: &mut H| stop_asking(host, id))
        .build(k)
        .key(id.key("once-ready-cancel"))
        .autofocus();
    Dialog::new(id.key("once-ready"), title)
        .child(widgets::dialog_body(k, widgets::working(k, says)))
        .footer(row().child(cancel))
        .fit()
        .open(true)
        .on_close(move |host: &mut H| stop_asking(host, id))
        .build(k, layer);
}

/// That quitting waits for composer `id`'s message to go as `going` says, once the original is here, if it
/// `awaits_original`, or else its files are. Not quitting is the default, as it is wherever Ore waits to: the
/// message goes all the same.
fn before_quitting<H: ComposerHost>(
    host: &H,
    id: ComposerId,
    awaits_original: bool,
    going: Going,
    scheme: &Scheme,
    layer: &mut Vec<El>,
) {
    let k = &scheme.kit;
    let once = if awaits_original { "the original message is here" } else { "its files are attached" };
    let (title, goes, unsent) = match going {
        Going::Now => ("Sending your message before quitting…", "It goes", "it isn’t sent"),
        Going::At(_) => ("Scheduling your message before quitting…", "It’s scheduled", "it isn’t scheduled"),
    };
    let kept = match (following::is_kept_somewhere(host, id), awaits_original) {
        (false, _) => "",
        (true, true) => ", and what you wrote stays in Drafts",
        (true, false) => ", and stays in Drafts without them",
    };
    let lost = text(format!("If you quit now, {unsent}{kept}.")).font(k.ty.ui).color(k.c.text_base).wrap();
    let waits = widgets::working(k, format!("{goes} once {once}."));
    Confirm {
        key: &id.key("once-ready"),
        title: title.to_owned(),
        body: Some(widgets::dialog_body(k, col().gap(space::SM).child(waits).child(lost))),
        go: Answer { says: "Quit Now", key: &id.key("once-ready-quit"), variant: ButtonVariant::Danger },
        stay: Answer { says: "Don’t Quit", key: &id.key("once-ready-stay"), variant: ButtonVariant::Submit },
        stay_first: false,
    }
    .build(
        k,
        move |host: &mut H, _: &mut Tx| quitting::quit_now(host, id),
        move |host: &mut H, _: &mut Tx| quitting::stay(host),
        layer,
    );
}
