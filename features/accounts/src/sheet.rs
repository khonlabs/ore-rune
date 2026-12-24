//! The sheet itself: Add Account, with the form for the kind of account picked; Password Required;
//! or Sign In Required. Each opens on a guide: how the account signs in, beside a tile of its
//! mark, with the link that helps. Labels stand in a column to the left of their fields, so a form
//! of nine lines stays short; in a window too small for it, it scrolls between its title and its
//! buttons. What to put right shows under its field, and what signing in came to above the
//! buttons. The start of the buttons' row holds what Ore waits for
//! while it does, and otherwise the other way to add the same mail, where there is one. While the
//! person signs in on their service's page, the guide says where, and opens the page again for
//! them.

use ore_core::adding::{Field, Kind, Offer, Renewal, Service, Trial};
use ore_core::{Protocol, Security};
use ore_ui::{icons, space, widgets};
use rune::{Align, El, Icon, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Callout, Dialog, Kit, Link, Loader, SegmentedControl, State, TextInput};

use crate::{AccountsHost, Browser, Event, Form, Phase, Purpose, act, submit};

/// The sheet's width: room for a label, and an address or a server's name beside it.
const WIDTH: f32 = 64.0 * space::GRID;
/// The labels' column: room for the longest, App-Specific Password.
const LABEL_WIDTH: f32 = 20.0 * space::GRID;
/// A port's field: five digits and room to spare.
const PORT_WIDTH: f32 = 10.0 * space::GRID;
/// The tile a guide's mark sits on: as tall as its title and the first line of its words.
const TILE: f32 = 5.0 * space::GRID;
/// The mark on it.
const MARK: f32 = 2.5 * space::GRID;
/// Where an Apple Account makes app-specific passwords, under Sign-In and Security.
const APP_SPECIFIC_PASSWORDS: &str = "https://account.apple.com/account/manage";
/// Where a Google Account makes app passwords: the page is there once 2-Step Verification is on.
const APP_PASSWORDS: &str = "https://myaccount.google.com/apppasswords";

/// The sheet open on `form`, Add Account offering `offers`, and `instead` as the other way to add
/// the mail it adds, laid in `layer`.
pub(crate) fn view<H: AccountsHost>(
    form: &Form,
    offers: &[Offer],
    instead: Option<Offer>,
    k: &Kit,
    layer: &mut Vec<El>,
) {
    let (title, body) = match form.purpose() {
        Purpose::Add(offer) => ("Add Account", adding::<H>(form, *offer, offers, k)),
        Purpose::Renew { trial, .. } => ("Password Required", renewing::<H>(form, trial, k)),
        Purpose::SignInAgain(renewal) => ("Sign In Required", signing_in_again(form, renewal, k)),
    };
    let body = col().gap(space::MD).child(body).children(form.servers_said().map(|why| {
        Callout::danger().description(why.to_owned()).build(k).role("alert").key("account-sheet-servers-said")
    }));
    Dialog::new("account-sheet", title)
        .width(WIDTH)
        .child(widgets::dialog_body(k, body))
        .footer(footer::<H>(form, instead, k))
        .fit()
        // Another server's form is taller than Ore's smallest window: it scrolls under its title,
        // its buttons held in view.
        .body_scrollable(true)
        .open(true)
        .on_close(|host: &mut H| act(host, Event::Cancel))
        .build(k, layer);
}

/// Add Account: which kind of account, out of `offers`, and what adding it takes. Its segment is
/// the one either way to add the same mail stands in.
fn adding<H: AccountsHost>(form: &Form, offer: Offer, offers: &[Offer], k: &Kit) -> El {
    let picked = offers.iter().position(|&each| each == offer || Some(each) == offer.instead());
    let names: Vec<&str> = offers.iter().map(|offer| offer.name()).collect();
    // As wide as the body, in points, so a long name takes the room it needs from shorter ones.
    let across = WIDTH - 2.0 * widgets::dialog_inset(k);
    let mut kinds = SegmentedControl::new(&names, picked).label("Kind of account").width(Some(across)).on_pick(
        |host: &mut H, picked, _: &mut Tx| {
            if let Some(&offer) = crate::offers(host).get(picked) {
                act(host, Event::Pick(offer));
            }
        },
    );
    if form.phase().is_waiting() {
        for other in (0..offers.len()).filter(|&each| Some(each) != picked) {
            kinds = kinds.segment_state(other, State::Disabled);
        }
    }
    let kinds = kinds.build(k).key("account-sheet-kind");
    let about = match offer {
        Offer::Password(kind) => with_password::<H>(form, kind, k),
        Offer::Web(service) => on_page(form, service, k),
    };
    col().w_full().gap(space::LG).child(kinds).child(about)
}

/// What adding an account of `kind` takes: how it signs in, and its fields.
fn with_password<H: AccountsHost>(form: &Form, kind: Kind, k: &Kit) -> El {
    let about = match kind {
        Kind::Icloud => guide(
            k,
            &icons::KEY,
            "Sign in with an app-specific password",
            "Make one for Ore in your Apple Account and enter it with your iCloud Mail address, never the \
             account’s own password.",
            Some(app_specific_passwords(k)),
        ),
        Kind::Gmail => guide(
            k,
            &icons::KEY,
            "Sign in with an app password",
            "Make one for Ore in your Google Account and enter it with your Gmail address, never the account’s \
             own password. Google offers them once 2-Step Verification is on.",
            Some(app_passwords(k)),
        ),
        Kind::Imap => guide(
            k,
            &icons::MAIL,
            "Sign in to your provider’s servers",
            "Ore keeps your mail in step over IMAP and sends it through SMTP. Your provider’s help pages list its \
             servers.",
            None,
        ),
    };
    let email = match kind {
        Kind::Icloud => "you@icloud.com",
        Kind::Gmail => "you@gmail.com",
        Kind::Imap => "you@example.com",
    };
    let account = col()
        .w_full()
        .gap(space::SM)
        .child(entry(form, Field::Name, input::<H>(form, Field::Name, "Your name as recipients see it").autofocus(), k))
        .child(entry(form, Field::Email, input::<H>(form, Field::Email, email), k))
        .child(entry(form, Field::Password, password::<H>(form), k));
    let mut body = col().w_full().gap(space::LG).child(about).child(account);
    if kind == Kind::Imap {
        body = body.child(server::<H>(form, Protocol::Imap, "Incoming Mail (IMAP)", k)).child(server::<H>(
            form,
            Protocol::Smtp,
            "Outgoing Mail (SMTP)",
            k,
        ));
    }
    body
}

/// Password Required: which account, why, and the password.
fn renewing<H: AccountsHost>(form: &Form, trial: &Trial, k: &Kit) -> El {
    let email = &trial.email;
    let about = match trial.kind {
        Kind::Icloud => guide(
            k,
            &icons::KEY,
            email,
            "Enter a new app-specific password. One stops working once you revoke it or change your Apple \
             Account’s password.",
            Some(app_specific_passwords(k)),
        ),
        Kind::Gmail => guide(
            k,
            &icons::KEY,
            email,
            "Enter a new app password. One stops working once you revoke it or change your Google Account’s \
             password.",
            Some(app_passwords(k)),
        ),
        Kind::Imap => guide(k, &icons::KEY, email, "Enter its password to keep its mail in step.", None),
    };
    col().w_full().gap(space::LG).child(about).child(entry(form, Field::Password, password::<H>(form).autofocus(), k))
}

/// Adding an account of `service`'s, which the person signs in to on its page.
fn on_page(form: &Form, service: Service, k: &Kit) -> El {
    let name = service.name();
    let about = guide(
        k,
        &icons::LOCK,
        &format!("Sign in on {name}’s own page"),
        "In your browser, allow Ore to read, send and organize your mail. Ore never sees your password.",
        opened_again(form, service, k),
    );
    col().w_full().gap(space::MD).child(about).children(unopened(form, service, k))
}

/// Sign In Required: which account, and why it signs in again on its service's page.
fn signing_in_again(form: &Form, renewal: &Renewal, k: &Kit) -> El {
    let name = renewal.service.name();
    let about = guide(
        k,
        &icons::LOCK,
        &renewal.email,
        &format!(
            "{name} no longer lets Ore reach it: its sign-in ended, or was taken back. Sign in again on {name}’s \
             page, in your browser, to keep its mail in step."
        ),
        opened_again(form, renewal.service, k),
    );
    col().w_full().gap(space::MD).child(about).children(unopened(form, renewal.service, k))
}

/// What the sheet asks for, and how: `title` and `words` beside `glyph` on its tile, and the
/// `link` that helps, if there is one.
fn guide(k: &Kit, glyph: &'static Icon, title: &str, words: &str, link: Option<El>) -> El {
    let about = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::XS)
        .child(text(title.to_owned()).font(k.ty.ui_medium).color(k.c.text_base).wrap())
        .child(text(words.to_owned()).font(k.ty.ui).color(k.c.text_muted).wrap())
        .children(link.map(|link| row().pt(space::XS).child(link)));
    row()
        .w_full()
        .gap(space::MD)
        .items_start()
        .child(widgets::glyph_tile(k, glyph, TILE, MARK))
        .child(about)
        .key("account-sheet-guide")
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

/// The password's text field: an app-specific password shows the shape of one.
fn password<H: AccountsHost>(form: &Form) -> TextInput {
    let placeholder = match form.kind() {
        Some(Kind::Icloud) => "xxxx-xxxx-xxxx-xxxx",
        Some(Kind::Gmail) => "xxxx xxxx xxxx xxxx",
        Some(Kind::Imap) | None => "",
    };
    input::<H>(form, Field::Password, placeholder)
}

/// One of another kind's servers: where it is, how its connections are made private, and the
/// username it takes.
fn server<H: AccountsHost>(form: &Form, protocol: Protocol, title: &str, k: &Kit) -> El {
    let security = form.security(protocol);
    let host = input::<H>(form, Field::Host(protocol), &format!("{}.example.com", slug(protocol)));
    let port = input::<H>(form, Field::Port(protocol), &security.usual_port(protocol).to_string());
    let place = row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(el().grow(1.0).min_w(0.0).child(host.build(k).key(key(Field::Host(protocol)))))
        .child(el().w(PORT_WIDTH).child(port.build(k).key(key(Field::Port(protocol)))));
    let problem = form.problem(Field::Host(protocol)).or_else(|| form.problem(Field::Port(protocol)));
    let picked = Security::ALL.iter().position(|&each| each == security);
    let securities = SegmentedControl::new(&Security::ALL.map(Security::name), picked)
        .label(format!("{} security", protocol.name()))
        .fit()
        .on_pick(move |host: &mut H, picked, _: &mut Tx| {
            if let Some(&security) = Security::ALL.get(picked) {
                act(host, Event::Secure(protocol, security));
            }
        })
        .build(k)
        .key(format!("account-sheet-{}-security", slug(protocol)));
    let email = form.field(Field::Email).text.trim();
    let username = if email.is_empty() { "Your email address" } else { email };
    col()
        .w_full()
        .gap(space::SM)
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
        .child(labelled(k, "Server", place, problem))
        .child(labelled(k, "Security", securities, None))
        .child(entry(form, Field::Username(protocol), input::<H>(form, Field::Username(protocol), username), k))
}

/// `field`'s text field `input` with its label to its left, and what to put right in it under it.
fn entry(form: &Form, field: Field, input: TextInput, k: &Kit) -> El {
    labelled(k, label(field, form.kind()), input.build(k).key(key(field)), form.problem(field))
}

/// The text field for `field`, waiting while Ore signs in.
fn input<H: AccountsHost>(form: &Form, field: Field, placeholder: &str) -> TextInput {
    let problem = form.problem(field);
    let mut input = TextInput::new(form.field(field))
        .width(None)
        .label(label(field, form.kind()))
        .placeholder(placeholder)
        .spellcheck(field == Field::Name)
        .invalid(problem.is_some())
        .read_only(form.phase().is_waiting())
        .on_edit_opt(move |host: &mut H| host.sheet_mut().field_mut(field))
        .on_change(|host: &mut H, _: &mut Tx| act(host, Event::Edited))
        .on_submit(|host: &mut H, _: &mut Tx| submit(host));
    if field == Field::Password {
        input = input.secure();
    }
    if let Some(why) = problem {
        input = input.description(why);
    }
    input
}

/// `control` beside its `label`, with `problem` under it.
fn labelled(k: &Kit, label: &str, control: El, problem: Option<&str>) -> El {
    let name =
        text(label.to_owned()).font(k.ty.ui).color(k.c.text_muted).align(Align::End).w(LABEL_WIDTH).a11y_hidden();
    let line = row().w_full().gap(space::SM).center_y().child(name).child(el().grow(1.0).min_w(0.0).child(control));
    col().w_full().gap(space::XS).child(line).children(problem.map(|why| {
        row()
            .w_full()
            .gap(space::SM)
            .child(el().w(LABEL_WIDTH))
            .child(text(why.to_owned()).font(k.ty.caption()).color(k.c.danger.fg).wrap().grow(1.0).min_w(0.0))
    }))
}

fn app_specific_passwords(k: &Kit) -> El {
    Link::new("Create an App-Specific Password…")
        .href(APP_SPECIFIC_PASSWORDS)
        .help("Opens your Apple Account’s Sign-In and Security page")
        .build(k)
        .key("account-sheet-app-specific-passwords")
}

fn app_passwords(k: &Kit) -> El {
    Link::new("Create an App Password…")
        .href(APP_PASSWORDS)
        .help("Opens your Google Account’s App Passwords page")
        .build(k)
        .key("account-sheet-app-passwords")
}

/// At its start, what Ore waits for while it does, and otherwise the way to add the mail
/// `instead`, if there is one; then Cancel, and Sign In or Save.
fn footer<H: AccountsHost>(form: &Form, instead: Option<Offer>, k: &Kit) -> El {
    let start = match waiting_for(form) {
        Some(words) => Some(
            row()
                .gap(space::SM)
                .center_y()
                .child(Loader::new().size(14.0).build(k))
                .child(text(words).font(k.ty.ui).color(k.c.text_muted))
                .key("account-sheet-signing-in"),
        ),
        None => instead.map(|other| other_way::<H>(other, k)),
    };
    let yes = match (form.service(), form.purpose()) {
        (Some(service), _) => format!("Sign In with {}…", service.name()),
        (None, Purpose::Renew { .. }) => "Save".to_owned(),
        (None, _) => "Sign In".to_owned(),
    };
    let mut submit_button = Button::new(yes).variant(ButtonVariant::Submit).on_press(|host: &mut H| submit(host));
    if !form.can_submit() {
        submit_button = submit_button.state(State::Disabled);
    }
    row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .children(start)
        .child(el().grow(1.0))
        .child(
            Button::new("Cancel")
                .on_press(|host: &mut H| act(host, Event::Cancel))
                .build(k)
                .key("account-sheet-cancel"),
        )
        .child(submit_button.build(k).key("account-sheet-submit").default_button())
}

/// The link to the `other` way to add the same mail.
fn other_way<H: AccountsHost>(other: Offer, k: &Kit) -> El {
    let words = match other {
        Offer::Password(_) => "Use an App Password Instead".to_owned(),
        Offer::Web(service) => format!("Sign In with {} Instead", service.name()),
    };
    Link::new(words).on_press(|host: &mut H| act(host, Event::Instead)).build(k).key("account-sheet-instead")
}

/// What Ore waits for, while it does.
fn waiting_for(form: &Form) -> Option<String> {
    match form.phase() {
        Phase::Entering(_) => None,
        Phase::SigningIn => Some("Signing in…".to_owned()),
        Phase::InBrowser(Browser::Opening) => {
            form.service().map(|service| format!("Opening {}’s page…", service.name()))
        }
        Phase::InBrowser(Browser::Opened(_) | Browser::Unopened { .. }) => {
            Some("Waiting for you to sign in…".to_owned())
        }
    }
}

/// What `field` is called on a form for an account of `kind`.
fn label(field: Field, kind: Option<Kind>) -> &'static str {
    match field {
        Field::Name => "Name",
        Field::Email => "Email",
        Field::Password if kind == Some(Kind::Icloud) => "App-Specific Password",
        Field::Password if kind == Some(Kind::Gmail) => "App Password",
        Field::Password => "Password",
        Field::Host(_) => "Server",
        Field::Port(_) => "Port",
        Field::Username(_) => "Username",
    }
}

/// The element key of `field`'s text field.
pub(crate) fn key(field: Field) -> String {
    match field {
        Field::Name => "account-sheet-name".to_owned(),
        Field::Email => "account-sheet-email".to_owned(),
        Field::Password => "account-sheet-password".to_owned(),
        Field::Host(protocol) => format!("account-sheet-{}-host", slug(protocol)),
        Field::Port(protocol) => format!("account-sheet-{}-port", slug(protocol)),
        Field::Username(protocol) => format!("account-sheet-{}-username", slug(protocol)),
    }
}

fn slug(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Imap => "imap",
        Protocol::Smtp => "smtp",
    }
}
