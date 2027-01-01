//! Signing in on a service's own page: where that is, and what the person gives first for a page that
//! lets Ore in through a client of theirs, its file, or of the founder's, their code. Signing in again,
//! they pick among the client before, where Ore kept it, and another. While they are on the page, the
//! guide opens it again for them.

use ore_core::adding::{Field, GoogleClient, Renewal, Service, Via};
use ore_ui::{icons, space};
use rune::{El, FileDialogOptions, Tx, col, el, row, text};
use rune_kit::{Button, Callout, Kit, Link, Loader, State};

use super::{entry, guide, input, labelled, via_name, ways};
use crate::{AccountsHost, Again, Browser, ClientFile, Event, Form, Phase, act};

/// Where Google makes a client only its maker signs in through, with the APIs Ore asks turned on for it:
/// one that reads mail needs no review by Google then, and no one else can use it
/// (<https://support.google.com/cloud/answer/15544987>).
const MAKE_A_CLIENT: &str = "https://console.cloud.google.com/auth/overview/personal?apis=ws&clientType=desktop";

/// Adding an account the person signs in to `via` its service's page.
pub(super) fn adding<H: AccountsHost>(form: &Form, via: Via, k: &Kit) -> El {
    let (title, words) = match via {
        Via::Microsoft => (
            "Sign in on Microsoft’s own page",
            "In your browser, allow Ore to read, send and organize your mail. Ore never sees your password.",
        ),
        Via::OwnGoogle => (
            "Sign in through a Google client of your own",
            "For an account that can’t have app passwords, such as a school’s or a workplace’s. In Google Cloud, \
             signed in as that account, make a client of the type Desktop app and download its JSON: Google offers \
             it only once.",
        ),
        Via::FounderGoogle => (
            "Sign in through the founder’s Google client",
            "For people Ore’s founder gave the secret code to. You sign in on Google’s own page, which may warn \
             that it hasn’t verified the client, and Ore never sees your password.",
        ),
    };
    let about = guide(k, &icons::LOCK, title, words, help(form, via, k));
    asking::<H>(form, about, via.service(), Some(via), k)
}

/// Sign In Required: which account, why it signs in again, and `through` which client.
pub(super) fn signing_in_again<H: AccountsHost>(
    host: &H,
    form: &Form,
    renewal: &Renewal,
    through: Again,
    k: &Kit,
) -> El {
    let (service, name) = (renewal.service, renewal.service.name());
    let words = match through {
        Again::Given { kept: false, .. } => format!(
            "Ore has no {name} client of its own any more: each account signs in through yours, or the founder’s. \
             Sign in again through one on {name}’s page, in your browser, to keep its mail in step."
        ),
        _ => format!(
            "{name} no longer lets Ore reach it: its sign-in ended, or was taken back. Sign in again on {name}’s \
             page, in your browser, to keep its mail in step."
        ),
    };
    let link = match through.choice() {
        Some(via) => help(form, via, k),
        None => opened_again(form, service, k),
    };
    let about = guide(k, &icons::LOCK, &renewal.email, &words, link);
    let choices = crate::choices(host, form);
    let names: Vec<&str> = choices.iter().map(|choice| choice.map_or("Same as Before", via_name)).collect();
    let picked = choices.iter().position(|&choice| choice == through.choice());
    let clients = ways(form, &names, picked, k, |host: &mut H, picked| {
        let chosen = host.sheet().form().and_then(|form| crate::choices(host, form).get(picked).copied());
        if let Some(chosen) = chosen {
            act(host, Event::PickAgain(chosen));
        }
    });
    let asked = asking::<H>(form, about, service, through.choice(), k);
    col().w_full().gap(space::LG).children(clients).child(asked)
}

/// `about`, and under it what the person gives to sign in `via` the page of `service`, when they give
/// anything; and, when their browser didn't open the page, the way to.
fn asking<H: AccountsHost>(form: &Form, about: El, service: Service, via: Option<Via>, k: &Kit) -> El {
    let given = match via {
        Some(Via::OwnGoogle) => Some(client_file::<H>(form, k)),
        Some(Via::FounderGoogle) => {
            let code = input::<H>(form, Field::FounderCode, "").autofocus();
            Some(entry(form, Field::FounderCode, code, k))
        }
        Some(Via::Microsoft) | None => None,
    };
    let asked = col().w_full().gap(space::LG).child(about).children(given);
    col().w_full().gap(space::MD).child(asked).children(unopened(form, service, k))
}

/// The link that helps the person sign in `via` a page: where they make their own client, until they are
/// on the page.
fn help(form: &Form, via: Via, k: &Kit) -> Option<El> {
    opened_again(form, via.service(), k).or_else(|| {
        (via == Via::OwnGoogle).then(|| {
            Link::new("Make a Client in Google Cloud…")
                .href(MAKE_A_CLIENT)
                .help("Opens Google Cloud’s page for a client only you sign in through")
                .build(k)
                .key("account-sheet-make-client")
        })
    })
}

/// The file of the person's own client: the button that chooses it, and, once Ore has read one, whose it
/// is.
fn client_file<H: AccountsHost>(form: &Form, k: &Kit) -> El {
    let (says, chosen, problem) = match form.client() {
        ClientFile::None => ("Choose JSON File…", None, None),
        ClientFile::Unread(why) => ("Choose Another…", None, Some(why.as_str())),
        ClientFile::Reading(_) => ("Choose Another…", Some(Loader::new().size(14.0).build(k)), None),
        ClientFile::Read(client) => ("Choose Another…", Some(chosen(client, k)), None),
    };
    let waits = form.phase().is_waiting() || matches!(form.client(), ClientFile::Reading(_));
    let mut choose = Button::new(says).on_press(|_: &mut H, tx: &mut Tx| choose_file::<H>(tx));
    if waits {
        choose = choose.state(State::Disabled);
    }
    let control = row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .children(chosen.map(|chosen| el().grow(1.0).min_w(0.0).child(chosen)))
        .child(choose.build(k).key("account-sheet-client-file"));
    labelled(k, "OAuth Client", control, problem)
}

/// The client chosen, by its project, which its maker named, and its id, which begins with the
/// project's number.
fn chosen(client: &GoogleClient, k: &Kit) -> El {
    let (name, id) = match &client.project {
        Some(project) => (project.as_str(), Some(client.id.as_str())),
        None => (client.id.as_str(), None),
    };
    col()
        .w_full()
        .child(text(name.to_owned()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .children(id.map(|id| text(id.to_owned()).font(k.ty.caption()).color(k.c.text_muted).truncate()))
        .key("account-sheet-client")
}

/// Asks the person for the file of their own client, in the system's file dialog.
fn choose_file<H: AccountsHost>(tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Choose Your OAuth Client’s JSON File".to_owned(),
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

/// The link that opens `service`'s page again, while the person signs in on it.
fn opened_again(form: &Form, service: Service, k: &Kit) -> Option<El> {
    match form.phase() {
        Phase::InBrowser(Browser::Opened(page)) => {
            Some(open_page(format!("Open {}’s Page Again", service.name()), page, k))
        }
        _ => None,
    }
}

/// When the browser didn't open `service`'s page, why, and the way to open it.
fn unopened(form: &Form, service: Service, k: &Kit) -> Option<El> {
    let name = service.name();
    match form.phase() {
        Phase::InBrowser(Browser::Unopened { page, why }) => Some(
            Callout::warning()
                .description(format!("Your browser didn’t open {name}’s page: {why}."))
                .action(open_page(format!("Open {name}’s Page"), page, k))
                .build(k)
                .role("alert")
                .key("account-sheet-unopened"),
        ),
        _ => None,
    }
}

fn open_page(words: String, page: &str, k: &Kit) -> El {
    Link::new(words).href(page).help("Opens the page in your browser").build(k).key("account-sheet-open-page")
}
