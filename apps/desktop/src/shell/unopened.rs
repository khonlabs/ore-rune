//! What the window shows when the mail file couldn't be opened: why, and what the person can do
//! about it. Nothing happens to the file unless they ask: they can look at it, have it opened
//! again, or set it aside and start over, which waits for their word.

use ore_ui::{Scheme, space, widgets};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Kit};

use crate::App;
use crate::app::{Mail, MailEvent, Unopened};

/// The button that shows a file in the system's file manager, named as the system names it.
const SHOW_FILE: &str = if cfg!(target_os = "macos") {
    "Show in Finder"
} else if cfg!(target_os = "windows") {
    "Show in Explorer"
} else {
    "Show in Folder"
};

/// Why the file couldn't be opened, and the buttons for what to do. Opening it again is the
/// emphasised one: whatever kept it from opening may have passed, and it changes nothing.
pub(super) fn page(unopened: &Unopened, k: &Kit) -> El {
    let actions = row()
        .gap(space::SM)
        .child(
            Button::new(SHOW_FILE)
                .on_press_tx(|s: &mut App, tx: &mut Tx| s.show_mail_file(tx))
                .build(k)
                .key("mail-show-file"),
        )
        .child(
            Button::new("Start Over…")
                .on_press(|s: &mut App| s.step_mail(MailEvent::AskToStartOver))
                .build(k)
                .key("mail-start-over"),
        )
        .child(
            Button::new("Try Again")
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut App| s.step_mail(MailEvent::TryAgain))
                .build(k)
                .key("mail-try-again"),
        );
    widgets::empty_state_with_actions(k, "Your mail couldn’t be opened", &unopened.why, actions)
}

/// The question before the file is set aside, while the person is asked. Keeping the file is
/// the default: Cancel is the emphasised button, at the end where a dialog's default goes, and
/// Return, Space and Escape all keep it. Only a deliberate press starts over.
pub(super) fn dialog(s: &App, scheme: &Scheme, layer: &mut Vec<El>) {
    if !matches!(s.mail, Mail::ConfirmingStartOver(_)) {
        return;
    }
    let k = &scheme.kit;
    let says = [
        "Ore moves your mail file into the Backups folder beside it, and starts again with a new, empty one.",
        "Mail on your servers is untouched: add your accounts again and it comes back. Anything kept only on this \
         computer, such as drafts not yet sent, stays in the backup.",
    ];
    let body = col().gap(space::SM).children(says.map(|line| text(line).font(k.ty.ui).color(k.c.text_base).wrap()));
    let footer = row()
        .gap(space::SM)
        .child(
            Button::new("Start Over")
                .variant(ButtonVariant::Danger)
                .on_press(|s: &mut App| s.step_mail(MailEvent::StartOver))
                .build(k)
                .key("mail-start-over-confirm"),
        )
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut App| s.step_mail(MailEvent::KeepFile))
                .build(k)
                .key("mail-start-over-cancel")
                .default_button()
                .autofocus(),
        );
    Dialog::new("mail-start-over-check", "Set your mail aside and start over?")
        .child(widgets::dialog_body(k, body))
        .footer(footer)
        .fit()
        .open(true)
        .on_close(|s: &mut App| s.step_mail(MailEvent::KeepFile))
        .build(k, layer);
}
