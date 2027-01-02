//! The sheet itself: Add Account, on the providers to choose among ([`picker`](crate::picker)) or on
//! the form for one; or Reconnect Account. A form is headed by whose mail it is, beside its mark. What
//! it asks for stands in one column, each field under its label ([`fields`]), with what the person has
//! to know first right where they need it; a page's sign-in asks for what lets Ore in on it ([`page`]).
//! In a window too small for it, it scrolls between its title and its buttons. What the sign-in waits
//! for, or came to, shows at its end.

mod fields;
mod page;

use ore_core::Protocol;
use ore_core::adding::{Failure, Kind, Offer, Remedy, Trial, Via};
use ore_ui::{icons, space, surface, widgets};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, Callout, ControlSize, Dialog, Kit, Link, LinkUnderline, LinkVariant, Loader,
    SegmentedControl, State,
};

use crate::{AccountsHost, Browser, Event, Form, Phase, Purpose, Sheet, act, picker, provider, submit};

#[cfg(test)]
pub(crate) use fields::key;

/// The sheet's width: two columns of providers, or a field as wide as an address is long.
const WIDTH: f32 = 56.0 * space::GRID;
/// The mark a form is headed by: as tall as the two lines beside it.
const MARK: f32 = 5.0 * space::GRID;
/// The loader beside what Ore waits for.
const LOADER: f32 = 14.0;

/// The sheet of `host`, laid in `layer` while it is open.
pub(crate) fn view<H: AccountsHost>(host: &H, k: &Kit, layer: &mut Vec<El>) {
    let (title, body, footer) = match host.sheet() {
        Sheet::Closed => return,
        Sheet::Choosing => ("Add Account", picker::view(host, k), None),
        Sheet::Open(form) => {
            let title = if form.offer().is_some() { "Add Account" } else { "Reconnect Account" };
            (title, filled_in(host, form, k), Some(footer::<H>(form, k)))
        }
    };
    let mut dialog = Dialog::new("account-sheet", title)
        .width(WIDTH)
        .child(widgets::dialog_body(k, body))
        .fit()
        // Another server's form is taller than Ore's smallest window: it scrolls under its title,
        // its buttons held in view.
        .body_scrollable(true)
        .open(true)
        .on_close(|host: &mut H| act(host, Event::Cancel));
    if let Some(footer) = footer {
        dialog = dialog.footer(footer);
    }
    dialog.build(k, layer);
}

/// What `form` asks for, and at its end what its sign-in waits for or came to.
fn filled_in<H: AccountsHost>(host: &H, form: &Form, k: &Kit) -> El {
    let asked = match form.purpose() {
        Purpose::Add(offer) => adding(host, form, *offer, k),
        Purpose::Renew { trial, .. } => renewing::<H>(form, trial, k),
        Purpose::SignInAgain { renewal, through } => page::signing_in_again(host, form, renewal, *through, k),
    };
    col().w_full().gap(space::MD).child(asked).children(notice(form, k)).key("account-sheet-form")
}

/// Add Account: whose mail it adds, the ways to where there are several, and what the one picked asks
/// for.
fn adding<H: AccountsHost>(host: &H, form: &Form, offer: Offer, k: &Kit) -> El {
    let asked = match offer {
        Offer::Password(kind) => with_password::<H>(form, kind, k),
        Offer::Web(via) => page::adding(host, form, via, k),
    };
    col()
        .w_full()
        .gap(space::MD)
        .child(heading(k, offer, offer.name(), provider::covers(offer)))
        .children(ways(host, form, offer, k))
        .child(asked)
}

/// Whose mail a form is about: `title` and `words` beside the mark of `offer`.
fn heading(k: &Kit, offer: Offer, title: &str, words: &str) -> El {
    let about = col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(title.to_owned()).font(k.ty.ui_medium).color(k.c.text_base).wrap())
        .child(text(words.to_owned()).font(k.ty.ui).color(k.c.text_muted).wrap());
    row()
        .w_full()
        .gap(space::SM + space::XS)
        .items_start()
        .child(provider::mark(k, offer, MARK))
        .child(about)
        .key("account-sheet-heading")
}

/// The ways to add the mail of `offer`, to pick between, as far as `host` can add it. None when that is
/// no choice.
fn ways<H: AccountsHost>(host: &H, form: &Form, offer: Offer, k: &Kit) -> Option<El> {
    let ways = crate::ways(host, offer);
    if ways.len() < 2 {
        return None;
    }
    // The founder's client is turned to from one of the person's own: both are on Google's page.
    let on_the_page = |way: Offer| matches!((way, offer), (Offer::Web(_), Offer::Web(_)));
    let picked = ways.iter().position(|&way| way == offer || on_the_page(way));
    let names: Vec<&str> = ways.iter().map(|&way| way_name(way)).collect();
    let mut choice = SegmentedControl::new(&names, picked)
        .label("Sign in with")
        .width(Some(WIDTH - 2.0 * widgets::dialog_inset(k)))
        .on_pick(move |host: &mut H, picked, _: &mut Tx| {
            if let Some(&way) = crate::ways(host, offer).get(picked) {
                act(host, Event::Turn(way));
            }
        });
    if form.phase().is_waiting() {
        for other in (0..ways.len()).filter(|&way| Some(way) != picked) {
            choice = choice.segment_state(other, State::Disabled);
        }
    }
    Some(choice.build(k).key("account-sheet-way"))
}

/// What a way to add Gmail is called beside the other.
fn way_name(way: Offer) -> &'static str {
    match way {
        Offer::Password(kind) => kind.passcode().name(),
        Offer::Web(Via::Microsoft) => "Microsoft Sign‑In",
        Offer::Web(Via::OwnGoogle | Via::FounderGoogle) => "Google Sign‑In",
    }
}

/// The fields of an account of `kind`, and its servers, or where Ore knows them to be.
fn with_password<H: AccountsHost>(form: &Form, kind: Kind, k: &Kit) -> El {
    let fields = fields::account::<H>(form, kind, k);
    let fields =
        if kind == Kind::Imap {
            fields
                .child(fields::server::<H>(form, Protocol::Imap, "Incoming Mail (IMAP)", k))
                .child(fields::server::<H>(form, Protocol::Smtp, "Outgoing Mail (SMTP)", k))
        } else {
            fields.children(known_servers::<H>(form, k))
        };
    fields.key("account-sheet-fields")
}

/// Where the servers of a provider Ore knows are, and the way to name others: a provider may keep an
/// account elsewhere.
fn known_servers<H: AccountsHost>(form: &Form, k: &Kit) -> Option<El> {
    let servers = form.preset_servers()?;
    let hosts = format!("{} and {}", servers.imap.host, servers.smtp.host);
    let hosts = text(hosts).font(k.ty.caption()).color(k.c.text_faint).truncate().shrink().min_w(0.0);
    let edit = aside::<H>(form, "Edit Servers", Event::EditServers, k).key("account-sheet-edit-servers");
    let servers = row().w_full().gap(space::SM).center_y().justify_between().child(hosts).child(edit);
    Some(servers.key("account-sheet-servers"))
}

/// Reconnect Account, for one that signs in with a password: which, and the password.
fn renewing<H: AccountsHost>(form: &Form, trial: &Trial, k: &Kit) -> El {
    let kind = trial.kind;
    let refuses = if kind == Kind::Imap { "Its mail server" } else { kind.name() };
    let passcode = match kind.passcode().name() {
        "Password" => "its password again".to_owned(),
        made => format!("a new {}", made.to_lowercase()),
    };
    let words = format!("{refuses} no longer lets Ore in. Enter {passcode} to keep its mail in step.");
    col()
        .w_full()
        .gap(space::MD)
        .child(heading(k, Offer::Password(kind), &trial.email, &words))
        .child(fields::password_alone::<H>(form, kind, k))
}

/// A way on that few people need, said quietly under what most do: `says`, underlined, which moves the
/// form on by `to`.
fn aside<H: AccountsHost>(form: &Form, says: &str, to: Event<'static>, k: &Kit) -> El {
    let mut link = Link::new(says)
        .variant(LinkVariant::Muted)
        .underline(LinkUnderline::Always)
        .font(k.ty.caption())
        .on_press(move |host: &mut H| act(host, to.clone()));
    if form.phase().is_waiting() {
        link = link.state(State::Disabled);
    }
    link.build(k)
}

/// A link that opens `page` in the person's browser, in the size of the words around it.
fn outside(k: &Kit, says: impl Into<String>, page: &str) -> Link {
    Link::new(says)
        .href(page)
        .control_size(ControlSize::Small)
        .font(k.ty.caption())
        .trailing_icon(&icons::OPEN_OUTSIDE)
        .help("Opens the page in your browser")
}

/// What the person's sign-in on a page waits for, or what the last sign-in came to, where that is no
/// field's to put right.
fn notice(form: &Form, k: &Kit) -> Option<El> {
    match form.phase() {
        Phase::Entering(_) => form.servers_said().map(|failure| said(failure, k)),
        Phase::SigningIn => None,
        Phase::InBrowser(browser) => form.service().map(|service| in_browser(browser, service.name(), k)),
    }
}

/// What signing in last came to, with the page where the person puts it right, where there is one.
fn said(failure: &Failure, k: &Kit) -> El {
    let mut callout = Callout::danger().description(failure.why.clone());
    if let Some(Remedy { does, page }) = &failure.remedy {
        callout = callout.action(outside(k, does.clone(), page).build(k).key("account-sheet-remedy"));
    }
    callout.build(k).role("alert").key("account-sheet-servers-said")
}

/// Where the sign-in on the page of the service named `service` stands, and the way to open it again.
fn in_browser(browser: &Browser, service: &str, k: &Kit) -> El {
    let open = |says: &str, page: &str| outside(k, says, page).build(k).key("account-sheet-open-page");
    let (words, again) = match browser {
        Browser::Unopened { page, why } => {
            return Callout::warning()
                .description(format!("Your browser didn’t open {service}’s page: {why}."))
                .action(open("Open the Page", page))
                .build(k)
                .role("alert")
                .key("account-sheet-unopened");
        }
        Browser::Opening => (format!("Opening {service}’s page…"), None),
        Browser::Opened(page) => ("Finish signing in, in your browser.".to_owned(), Some(open("Open Again", page))),
    };
    let words = text(words).font(k.ty.ui).color(k.c.text_muted).wrap().grow(1.0).min_w(0.0);
    let waiting = row()
        .w_full()
        .gap(space::SM)
        .padding(space::SM + space::XS)
        .center_y()
        .child(Loader::new().size(LOADER).build(k))
        .child(words)
        .children(again);
    surface::card(k, waiting).key("account-sheet-waiting")
}

/// Back to the providers, while an account is added; then Cancel, and the one that signs in.
fn footer<H: AccountsHost>(form: &Form, k: &Kit) -> El {
    let back = form.goes_back().then(|| {
        Button::new("Back")
            .variant(ButtonVariant::GhostMuted)
            .on_press(|host: &mut H| act(host, Event::Choose))
            .build(k)
            .key("account-sheet-back")
    });
    let signing_in = *form.phase() == Phase::SigningIn;
    let says = match (form.service(), form.purpose()) {
        _ if signing_in => "Signing In…".to_owned(),
        (Some(service), _) => format!("Continue with {}", service.name()),
        (None, Purpose::Renew { .. }) => "Reconnect".to_owned(),
        (None, _) => "Sign In".to_owned(),
    };
    let mut submit_button = Button::new(says).variant(ButtonVariant::Submit).on_press(|host: &mut H| submit(host));
    if signing_in {
        let k = k.clone();
        submit_button = submit_button.leading_with(move |ink| Loader::new().size(LOADER).color(ink).build(&k));
    }
    if !form.can_submit() {
        submit_button = submit_button.state(State::Disabled);
    }
    row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .children(back)
        .child(el().grow(1.0))
        .child(
            Button::new("Cancel")
                .on_press(|host: &mut H| act(host, Event::Cancel))
                .build(k)
                .key("account-sheet-cancel"),
        )
        .child(submit_button.build(k).key("account-sheet-submit").default_button())
}
