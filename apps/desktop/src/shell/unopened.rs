//! What the window shows when the mail file couldn't be opened, or another Ore has it open: why,
//! and what the person can do about it. Nothing happens to the file unless they ask: they can look
//! at it, have it opened again, or set it aside and start over, which waits for their word.

use ore_ui::widgets::{self, Answer, Confirm};
use ore_ui::{Scheme, space};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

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
                .on_press(|s: &mut App, tx: &mut Tx| s.show_mail_file(tx))
                .build(k)
                .key("mail-show-file"),
        )
        .child(
            Button::new("Start Over…")
                .on_press(|s: &mut App| s.step_mail(MailEvent::AskToStartOver))
                .build(k)
                .key("mail-start-over"),
        )
        .child(try_again(k));
    widgets::empty_state_with_actions(k, "Your mail couldn’t be opened", &unopened.why, actions)
}

/// That another Ore has the file open: nothing is wrong with it, so it isn't offered to be set aside.
pub(super) fn in_use(k: &Kit) -> El {
    let why = "Two at once would write over each other’s mail. Go on in the other one, or quit it and try again.";
    widgets::empty_state_with_actions(k, "Ore is already open", why, try_again(k))
}

fn try_again(k: &Kit) -> El {
    Button::new("Try Again")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut App| s.step_mail(MailEvent::TryAgain))
        .build(k)
        .key("mail-try-again")
}

/// The question before the file is set aside, while the person is asked.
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
    Confirm {
        key: "mail-start-over-check",
        title: "Set your mail aside and start over?".to_owned(),
        body: Some(widgets::dialog_body(k, body)),
        go: Answer { says: "Start Over", key: "mail-start-over-confirm", variant: ButtonVariant::Danger },
        stay: Answer { says: "Cancel", key: "mail-start-over-cancel", variant: ButtonVariant::Submit },
        stay_first: false,
    }
    .build(
        k,
        |s: &mut App| s.step_mail(MailEvent::StartOver),
        |s: &mut App, _: &mut Tx| s.step_mail(MailEvent::KeepFile),
        layer,
    );
}
