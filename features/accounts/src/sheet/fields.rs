//! The fields of the sheet: each under its label, with the link that helps at the label's end, and under
//! it what to put right, or else what the person has to know first.

use ore_core::adding::{Field, Kind};
use ore_core::{Protocol, Security};
use ore_ui::space;
use rune::{El, Tx, col, el, row, text};
use rune_kit::{Kit, SegmentedControl, TextInput};

use super::outside;
use crate::{AccountsHost, Event, Form, act, provider, submit};

/// A port's field: five digits and room to spare.
const PORT_WIDTH: f32 = 10.0 * space::GRID;

/// Who an account of `kind` is, and its password: a column its servers may follow.
pub(super) fn account<H: AccountsHost>(form: &Form, kind: Kind, k: &Kit) -> El {
    let address = match kind {
        Kind::Icloud => "you@icloud.com",
        Kind::Gmail => "you@gmail.com",
        Kind::Preset(preset) => preset.example(),
        Kind::Imap => "you@example.com",
    };
    col()
        .w_full()
        .gap(space::MD)
        .child(entry(form, Field::Email, input::<H>(form, Field::Email, address).autofocus(), k))
        .child(password(form, kind, password_input::<H>(form, kind), k))
        .child(entry(form, Field::Name, input::<H>(form, Field::Name, "As recipients see it"), k))
}

/// The password of an account of `kind`, where it is all there is to enter.
pub(super) fn password_alone<H: AccountsHost>(form: &Form, kind: Kind, k: &Kit) -> El {
    password(form, kind, password_input::<H>(form, kind).autofocus(), k)
}

/// The password's text field: one its provider makes shows the shape it is given in.
fn password_input<H: AccountsHost>(form: &Form, kind: Kind) -> TextInput {
    let shape = match kind {
        Kind::Icloud => "xxxx-xxxx-xxxx-xxxx",
        Kind::Gmail => "xxxx xxxx xxxx xxxx",
        Kind::Preset(_) | Kind::Imap => "",
    };
    input::<H>(form, Field::Password, shape)
}

/// `input`, which takes the password of an account of `kind`, with where that comes from.
fn password(form: &Form, kind: Kind, input: TextInput, k: &Kit) -> El {
    let name = label(Field::Password, Some(kind));
    let help = provider::help(kind);
    let link = help.as_ref().map(|help| {
        outside(k, help.does, help.page)
            .a11y_label(format!("{}, {name}", help.does))
            .build(k)
            .key("account-sheet-password-help")
    });
    let under = Under::of(form.problem(Field::Password), help.map(|help| help.note));
    labelled(k, name, link, input.build(k).key(key(Field::Password)), under)
}

/// The code to the founder's client, and whose it is.
pub(super) fn invite_code<H: AccountsHost>(form: &Form, k: &Kit) -> El {
    let input = input::<H>(form, Field::FounderCode, "").autofocus().build(k).key(key(Field::FounderCode));
    let note = "From Ore’s founder. Google’s page may warn that it hasn’t verified the app.";
    let under = Under::of(form.problem(Field::FounderCode), Some(note));
    labelled(k, label(Field::FounderCode, None), None, input, under).key("account-sheet-invite")
}

/// One of another kind's servers: where it is, how its connections are made private, and the
/// username it takes.
pub(super) fn server<H: AccountsHost>(form: &Form, protocol: Protocol, title: &str, k: &Kit) -> El {
    let security = form.security(protocol);
    let host = input::<H>(form, Field::Host(protocol), &format!("{}.example.com", slug(protocol)));
    let port = input::<H>(form, Field::Port(protocol), &security.usual_port(protocol).to_string());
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
    let username = input::<H>(form, Field::Username(protocol), username);
    let place = row()
        .w_full()
        .gap(space::SM)
        .items_start()
        .child(el().grow(1.0).min_w(0.0).child(entry(form, Field::Host(protocol), host, k)))
        .child(el().w(PORT_WIDTH).child(entry(form, Field::Port(protocol), port, k)));
    let entrance = row()
        .w_full()
        .gap(space::SM)
        .items_start()
        .child(el().grow(1.0).min_w(0.0).child(entry(form, Field::Username(protocol), username, k)))
        .child(labelled(k, "Security", None, securities, None));
    col()
        .w_full()
        .gap(space::SM + space::XS)
        .pt(space::SM)
        .child(text(title.to_owned()).font(k.ty.ui_medium).color(k.c.text_base))
        .child(place)
        .child(entrance)
        .key(format!("account-sheet-{}", slug(protocol)))
}

/// What stands under a control.
enum Under<'a> {
    /// What to put right in it.
    Problem(&'a str),
    /// What the person has to know first.
    Note(&'a str),
}

impl<'a> Under<'a> {
    fn of(problem: Option<&'a str>, note: Option<&'a str>) -> Option<Self> {
        problem.map(Self::Problem).or(note.map(Self::Note))
    }
}

/// `field`'s text field `input` under its label, with what to put right in it.
fn entry(form: &Form, field: Field, input: TextInput, k: &Kit) -> El {
    let under = form.problem(field).map(Under::Problem);
    labelled(k, label(field, form.kind()), None, input.build(k).key(key(field)), under).w_full()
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

/// `control` under its `label`, at whose end is the `link` that helps, and with `under` below it.
fn labelled(k: &Kit, label: &str, link: Option<El>, control: El, under: Option<Under<'_>>) -> El {
    let name = text(label.to_owned()).font(k.ty.ui).color(k.c.text_muted).a11y_hidden();
    let head = row().w_full().gap(space::SM).center_y().justify_between().child(name).children(link);
    let under = under.map(|under| {
        let (words, ink) = match under {
            Under::Problem(why) => (why, k.c.danger.fg),
            Under::Note(note) => (note, k.c.text_faint),
        };
        text(words.to_owned()).font(k.ty.caption()).color(ink).wrap()
    });
    col().gap(space::XS).child(head).child(control).children(under)
}

/// What `field` is called on a form for an account of `kind`.
fn label(field: Field, kind: Option<Kind>) -> &'static str {
    match field {
        Field::Name => "Your Name",
        Field::Email => "Email",
        Field::Password => kind.unwrap_or(Kind::Imap).passcode().name(),
        Field::Host(_) => "Server",
        Field::Port(_) => "Port",
        Field::Username(_) => "Username",
        Field::FounderCode => "Invite Code",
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
        Field::FounderCode => "account-sheet-invite-code".to_owned(),
    }
}

fn slug(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Imap => "imap",
        Protocol::Smtp => "smtp",
    }
}
