//! Signing in on a service's own page, and what lets Ore in on it. Google's takes a client the person
//! made there once, in two steps the form leads them through, whose file they choose; the few with an
//! invite code turn to that from there. Signing in again goes through the client before where Ore kept
//! it, and another is turned to the same way.

use ore_core::adding::{GoogleClient, Offer, Renewal, Service, Via};
use ore_ui::{icons, space, surface};
use rune::{El, FileDialogOptions, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Loader};

use super::{LOADER, aside, fields, heading, outside};
use crate::{AccountsHost, Again, ClientFile, Event, Form, act};

/// Where Google makes a client only its maker signs in through, with the APIs Ore asks turned on for it:
/// one that reads mail needs no review by Google then, and no one else can use it
/// (<https://support.google.com/cloud/answer/15544987>).
const MAKE_A_CLIENT: &str = "https://console.cloud.google.com/auth/overview/personal?apis=ws&clientType=desktop";
/// The disc a step's number stands on, and the check that takes its place once the step is done.
const DISC: f32 = 3.0 * space::GRID;
const DONE: f32 = 1.5 * space::GRID;

/// Adding an account the person signs in to `via` its service's page.
pub(super) fn adding<H: AccountsHost>(host: &H, form: &Form, via: Via, k: &Kit) -> El {
    let words = match via {
        Via::Microsoft => {
            "You sign in on Microsoft’s own page, in your browser, and allow Ore to read, send and organize your \
             mail. Ore never sees your password."
        }
        Via::OwnGoogle => {
            "You sign in on Google’s own page. It suits a work or school account without app passwords, and takes \
             a little setting up, once."
        }
        Via::FounderGoogle => "You sign in on Google’s own page. Ore never sees your password.",
    };
    let words = text(words).font(k.ty.ui).color(k.c.text_muted).wrap();
    col()
        .w_full()
        .gap(space::MD)
        .child(words)
        .children(asked(host, form, via.service(), Some(via), k))
        .key("account-sheet-page")
}

/// Reconnect Account, for one that signs in on its service's page: which, and `through` which client.
pub(super) fn signing_in_again<H: AccountsHost>(
    host: &H,
    form: &Form,
    renewal: &Renewal,
    through: Again,
    k: &Kit,
) -> El {
    let (name, via) = match renewal.service {
        Service::Google => ("Google", Via::OwnGoogle),
        Service::Microsoft => ("Microsoft", Via::Microsoft),
    };
    let words = match through {
        Again::Given { kept: false, .. } => {
            format!("Ore can’t sign in to {name} as it did before. Set it up once more to keep its mail in step.")
        }
        _ => format!("{name} no longer lets Ore in. Sign in again on {name}’s page to keep its mail in step."),
    };
    col().w_full().gap(space::MD).child(heading(k, Offer::Web(via), &renewal.email, &words)).children(asked(
        host,
        form,
        renewal.service,
        through.choice(),
        k,
    ))
}

/// What the person gives to sign in `via` the page of `service`, when they give anything, over the other
/// clients they may turn to.
fn asked<H: AccountsHost>(host: &H, form: &Form, service: Service, via: Option<Via>, k: &Kit) -> Vec<El> {
    let given = match via {
        Some(Via::OwnGoogle) => Some(own_client::<H>(form, k)),
        Some(Via::FounderGoogle) => Some(fields::invite_code::<H>(form, k)),
        Some(Via::Microsoft) | None => None,
    };
    let others: Vec<El> = crate::other_clients(host, form, service, via)
        .into_iter()
        .map(|(other, to)| {
            let (says, key) = match other {
                None => ("Sign in as before", "account-sheet-as-before"),
                Some(Via::FounderGoogle) => ("Have an invite code?", "account-sheet-invited"),
                Some(Via::OwnGoogle | Via::Microsoft) => ("Use your own client file", "account-sheet-own-client"),
            };
            aside::<H>(form, says, to, k).key(key)
        })
        .collect();
    let others =
        (!others.is_empty()).then(|| row().w_full().gap(space::MD).children(others).key("account-sheet-other-clients"));
    given.into_iter().chain(others).collect()
}

/// The client of the person's own, in the two steps that take it from Google to Ore.
fn own_client<H: AccountsHost>(form: &Form, k: &Kit) -> El {
    // A file says its client was made, whoever's the first step was.
    let made = matches!(form.client(), ClientFile::Read(_));
    let numbered = |number| if made { Mark::Done } else { Mark::Number(number) };
    let make = outside(k, "Open Google Cloud", MAKE_A_CLIENT).build(k).key("account-sheet-make-client");
    col()
        .w_full()
        .gap(space::MD)
        .child(step(
            k,
            numbered("1"),
            "Create a client in Google Cloud",
            "Sign in there with this same account, and choose the type Desktop app.",
            make,
        ))
        .child(step(
            k,
            numbered("2"),
            "Choose its JSON file",
            "Google offers it to download as the client is created, and only then.",
            client_file::<H>(form, k),
        ))
        .key("account-sheet-steps")
}

/// What stands before a step.
enum Mark {
    Number(&'static str),
    Done,
}

/// One step of several: its mark on a disc, what it is and how, and the control that does it.
fn step(k: &Kit, mark: Mark, title: &'static str, words: &'static str, control: El) -> El {
    let mark = match mark {
        Mark::Number(number) => text(number).font(k.ty.caption()).color(k.c.text_muted),
        Mark::Done => icon(&icons::CHECK, DONE).color(k.c.icon_base),
    };
    let disc = el().size(DISC, DISC).radius(DISC / 2.0).fill(k.c.layer_02).center().child(mark).a11y_hidden();
    let what = col()
        .w_full()
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_base).wrap())
        .child(text(words).font(k.ty.caption()).color(k.c.text_muted).wrap());
    let about = col().grow(1.0).min_w(0.0).gap(space::SM).items_start().child(what).child(control);
    row().w_full().gap(space::SM + space::XS).items_start().child(disc).child(about)
}

/// The file of the person's own client: the button that chooses it, and, once Ore has read one, whose it
/// is.
fn client_file<H: AccountsHost>(form: &Form, k: &Kit) -> El {
    let waits = form.phase().is_waiting() || matches!(form.client(), ClientFile::Reading(_));
    let choose = |says: &str, variant: ButtonVariant| {
        let choose = Button::new(says).variant(variant).disabled(waits);
        choose.on_press(|_: &mut H, tx: &mut Tx| choose_file::<H>(tx)).build(k).key("account-sheet-client-file")
    };
    match form.client() {
        ClientFile::None => choose("Choose File…", ButtonVariant::Neutral),
        ClientFile::Reading(_) => row()
            .gap(space::SM)
            .center_y()
            .child(choose("Choose File…", ButtonVariant::Neutral))
            .child(Loader::new().size(LOADER).build(k)),
        ClientFile::Unread(why) => col()
            .w_full()
            .gap(space::SM)
            .items_start()
            .child(choose("Choose Another…", ButtonVariant::Neutral))
            .child(text(why.clone()).font(k.ty.caption()).color(k.c.danger.fg).wrap().role("alert")),
        ClientFile::Read(client) => {
            let chosen = row()
                .w_full()
                .gap(space::SM)
                .pl(space::SM + space::XS)
                .pr(space::XS)
                .py(space::XS)
                .center_y()
                .child(icon(&icons::FILE, 2.0 * space::GRID).color(k.c.icon_muted).a11y_hidden())
                .child(whose(client, k))
                .child(choose("Change…", ButtonVariant::GhostMuted));
            surface::card(k, chosen)
        }
    }
}

/// The client chosen, by its project, which its maker named, and its id, which begins with the
/// project's number.
fn whose(client: &GoogleClient, k: &Kit) -> El {
    let (name, id) = match &client.project {
        Some(project) => (project.as_str(), Some(client.id.as_str())),
        None => (client.id.as_str(), None),
    };
    col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(name.to_owned()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .children(id.map(|id| text(id.to_owned()).font(k.ty.caption()).color(k.c.text_muted).truncate()))
        .key("account-sheet-client")
}

/// Asks the person for the file of their own client, in the system's file dialog.
fn choose_file<H: AccountsHost>(tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Choose Your Google Client File".to_owned(),
        filters: vec![("JSON".to_owned(), vec!["json".to_owned()])],
        // It holds a secret: nothing to list among what was opened lately.
        add_to_recent: false,
        ..FileDialogOptions::default()
    };
    tx.open_file(options, |host: &mut H, chosen, _: &mut Tx| {
        if let Ok(Some(file)) = chosen {
            act(host, Event::ChoseClient(file));
        }
    });
}
