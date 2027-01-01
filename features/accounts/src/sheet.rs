//! The sheet itself: Add Account, with the form for the kind of account picked; Password Required;
//! or Sign In Required ([`page`]). Each opens on a guide: how the account signs in, beside a tile of
//! its mark, with the link that helps. Where there are several ways to, they are picked among over it
//! ([`ways`]). Labels stand in a column to the left of their fields, so a form of nine lines stays
//! short; in a window too small for it, it scrolls between its title and its buttons. What to put
//! right shows under its field, and what signing in came to above the buttons. The start of the
//! buttons' row holds what Ore waits for while it does.

mod page;

use ore_core::adding::{Failure, Field, Kind, Offer, Remedy, Trial, Via};
use ore_core::{Protocol, Security};
use ore_ui::{icons, space, widgets};
use rune::{Align, El, Icon, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Callout, Dialog, Kit, Link, Loader, SegmentedControl, State, TextInput};

use crate::{AccountsHost, Browser, Event, Form, Phase, Purpose, act, submit};

/// The sheet's width: room for a label, and beside it the ways to sign in, each by its whole name.
const WIDTH: f32 = 70.0 * space::GRID;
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

/// The sheet of `host` open on `form`, laid in `layer`.
pub(crate) fn view<H: AccountsHost>(host: &H, form: &Form, k: &Kit, layer: &mut Vec<El>) {
    let (title, body) = match form.purpose() {
        Purpose::Add(offer) => ("Add Account", adding(host, form, *offer, k)),
        Purpose::Renew { trial, .. } => ("Password Required", renewing::<H>(form, trial, k)),
        Purpose::SignInAgain { renewal, through } => {
            ("Sign In Required", page::signing_in_again(host, form, renewal, *through, k))
        }
    };
    let body = col().gap(space::MD).child(body).children(form.servers_said().map(|failure| said(failure, k)));
    Dialog::new("account-sheet", title)
        .width(WIDTH)
        .child(widgets::dialog_body(k, body))
        .footer(footer::<H>(form, k))
        .fit()
        // Another server's form is taller than Ore's smallest window: it scrolls under its title,
        // its buttons held in view.
        .body_scrollable(true)
        .open(true)
        .on_close(|host: &mut H| act(host, Event::Cancel))
        .build(k, layer);
}

/// What signing in last came to, with the page where the person puts it right, where there is one.
fn said(failure: &Failure, k: &Kit) -> El {
    let mut callout = Callout::danger().description(failure.why.clone());
    if let Some(Remedy { does, page }) = &failure.remedy {
        let link = Link::new(does.clone()).href(page).help("Opens the page in your browser");
        callout = callout.action(link.build(k).key("account-sheet-remedy"));
    }
    callout.build(k).role("alert").key("account-sheet-servers-said")
}

/// Add Account: which kind of account, out of what `host` offers, in which of the ways it can add that,
/// and what adding it takes.
fn adding<H: AccountsHost>(host: &H, form: &Form, offer: Offer, k: &Kit) -> El {
    let (offers, ways) = (crate::offers(host), crate::ways(host, offer));
    let names: Vec<&str> = offers.iter().map(|offer| offer.name()).collect();
    let picked = offers.iter().position(|each| offer.ways().contains(each));
    let kinds = SegmentedControl::new(&names, picked).label("Kind of account").width(Some(across(k))).on_pick(
        |host: &mut H, picked, _: &mut Tx| {
            if let Some(&offer) = crate::offers(host).get(picked) {
                act(host, Event::Pick(offer));
            }
        },
    );
    let kinds = waiting(kinds, form, names.len(), picked).build(k).key("account-sheet-kind");
    let names: Vec<&str> = ways.iter().map(|&way| way_name(way)).collect();
    let picked = ways.iter().position(|&way| way == offer);
    let ways = self::ways(form, &names, picked, k, move |host: &mut H, picked| {
        if let Some(&way) = crate::ways(host, offer).get(picked) {
            act(host, Event::PickWay(way));
        }
    });
    let about = match offer {
        Offer::Password(kind) => with_password::<H>(form, kind, k),
        Offer::Web(via) => page::adding::<H>(form, via, k),
    };
    col().w_full().gap(space::LG).child(kinds).children(ways).child(about)
}

/// How wide the sheet's body is: what a choice is given in points, so a long name takes the room it needs
/// from shorter ones.
fn across(k: &Kit) -> f32 {
    WIDTH - 2.0 * widgets::dialog_inset(k)
}

/// The ways to sign in by their `names`, to pick among, in the form's own columns as what it asks for
/// depends on it. None when there is no choice.
fn ways<H: AccountsHost>(
    form: &Form,
    names: &[&str],
    picked: Option<usize>,
    k: &Kit,
    pick: impl Fn(&mut H, usize) + Clone + 'static,
) -> Option<El> {
    const LABEL: &str = "Sign In With";
    (names.len() > 1).then(|| {
        let ways = SegmentedControl::new(names, picked)
            .label(LABEL)
            .width(Some(across(k) - LABEL_WIDTH - space::SM))
            .on_pick(move |host: &mut H, picked, _: &mut Tx| pick(host, picked));
        let ways = waiting(ways, form, names.len(), picked).build(k).key("account-sheet-way");
        labelled(k, LABEL, ways, None)
    })
}

/// `choice`, of `count` segments, all but the one `picked` waiting while Ore signs in.
fn waiting(choice: SegmentedControl, form: &Form, count: usize, picked: Option<usize>) -> SegmentedControl {
    if !form.phase().is_waiting() {
        return choice;
    }
    let others = (0..count).filter(|&each| Some(each) != picked);
    others.fold(choice, |choice, other| choice.segment_state(other, State::Disabled))
}

/// What a way to add Gmail is called beside the others.
fn way_name(way: Offer) -> &'static str {
    match way {
        Offer::Password(_) => "App Password",
        Offer::Web(via) => via_name(via),
    }
}

/// What signing in through each client is called beside the others.
fn via_name(via: Via) -> &'static str {
    match via {
        Via::Microsoft => "Microsoft",
        Via::OwnGoogle => "OAuth JSON",
        Via::FounderGoogle => "Founder Google",
    }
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
             own password. Google offers them once 2‑Step Verification is on.",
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
    if matches!(field, Field::Password | Field::FounderCode) {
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

/// At its start, what Ore waits for while it does; then Cancel, and Sign In or Save.
fn footer<H: AccountsHost>(form: &Form, k: &Kit) -> El {
    let waiting = waiting_for(form).map(|words| {
        row()
            .gap(space::SM)
            .center_y()
            .child(Loader::new().size(14.0).build(k))
            .child(text(words).font(k.ty.ui).color(k.c.text_muted))
            .key("account-sheet-signing-in")
    });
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
        .children(waiting)
        .child(el().grow(1.0))
        .child(
            Button::new("Cancel")
                .on_press(|host: &mut H| act(host, Event::Cancel))
                .build(k)
                .key("account-sheet-cancel"),
        )
        .child(submit_button.build(k).key("account-sheet-submit").default_button())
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
        Field::FounderCode => "Secret Code",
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
        Field::FounderCode => "account-sheet-founder-code".to_owned(),
    }
}

fn slug(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Imap => "imap",
        Protocol::Smtp => "smtp",
    }
}
