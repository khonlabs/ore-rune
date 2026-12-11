//! The window before Ore has any account: Ore's mark, a word of welcome, and the way in. Gmail,
//! the mail most people add, is the one emphasised button, with how it signs in under it; every
//! other kind of account Ore can add is a row in one list below. A line at the foot says where
//! the mail is kept. In a window too short for all of it, it scrolls.

use ore_core::adding::{Kind, Offer, Service};
use ore_ui::{Contrast, Scheme, icons, space, widgets};
use rune::{Align, El, Icon, Image, ScrollSpec, SurfaceFit, TextStyle, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::{AccountsHost, add, addable, offers};

/// The column the welcome stands in: a comfortable line to read, and room for a row's name and
/// what it says beside its tile.
const MEASURE: f32 = 50.0 * space::GRID;
/// Ore's mark, and the tile that stands in for it until it decodes.
const MARK: f32 = 12.0 * space::GRID;
/// The glyph on that tile.
const GLYPH: f32 = 6.0 * space::GRID;
/// How round the mark's corners are, for its side: as round as a glyph tile's.
const MARK_ROUNDING: f32 = 2.0 / 9.0;
/// How far the mark's glow falls below it, and how soft it is.
const GLOW: (f32, f32) = (space::SM, 8.0 * space::GRID);
/// The welcome's own words: a title over the window, larger than any other.
const TITLE: (f32, f32) = (28.0, 34.0);
/// A title's weight: heavier than any heading in the window.
const TITLE_WEIGHT: f32 = 600.0;
/// A row's tile, and the glyph on it.
const ROW_TILE: f32 = 4.0 * space::GRID;
const ROW_GLYPH: f32 = 2.0 * space::GRID;
/// The room around a row's tile and words, and between them.
const ROW_INSET: f32 = space::SM + space::XS;
/// The lines around the rows and between them.
const LINE: f32 = 1.0;
/// The glyph beside the line at the foot.
const FOOT_GLYPH: f32 = 1.5 * space::GRID;

/// The welcome, filling what it is laid in, headed by `mark`, Ore's app icon, once it decodes.
pub fn view<H: AccountsHost>(host: &H, scheme: &Scheme, mark: Option<&Image>) -> El {
    let k = &scheme.kit;
    let first = addable(host, Offer::default());
    let mut others = offers(host);
    others.retain(|&offer| Some(offer) != first);
    let content = col()
        .w_full()
        .max_w(MEASURE)
        .items_center()
        .child(mark_of(scheme, mark))
        .child(greeting(k).mt(space::LG))
        .children(first.map(|offer| first_choice::<H>(k, offer).mt(space::XL)))
        .children((!others.is_empty()).then(|| other_choices::<H>(k, &others, first.is_some()).mt(space::LG)))
        .child(foot(k).mt(space::XL));
    // Centred in the window while it fits, and from the top, scrolling, in one too short for it.
    let page = col().w_full().grow(1.0).center().padding(space::XL).child(content);
    col().key("welcome").w_full().h_full().min_h(0.0).scroll(ScrollSpec::default()).child(page)
}

/// Ore's mark: its app icon, or a glyph on a quiet tile until the icon decodes, lit from below in
/// the warm end of the window's wash. Where the system asks for more contrast, an edge holds it
/// instead. The words under it say what it is, so it says nothing itself.
fn mark_of(scheme: &Scheme, mark: Option<&Image>) -> El {
    let k = &scheme.kit;
    let shown = match mark {
        Some(mark) => el().size(MARK, MARK).radius(MARK * MARK_ROUNDING).pixels_fit(mark.pixels(), SurfaceFit::Fit),
        None => widgets::glyph_tile(k, &icons::INBOX, MARK, GLYPH),
    };
    let shown = match scheme.contrast {
        Contrast::Standard => k.elevate(shown.shadow(GLOW.0, GLOW.1, scheme.wash[0]), &k.elevation.raised),
        Contrast::Increased => shown.border(LINE, k.c.border_strong),
    };
    shown.key("welcome-mark").a11y_hidden()
}

/// The title, and a line on what Ore is and what to do first.
fn greeting(k: &Kit) -> El {
    let title = TextStyle { size: TITLE.0, line_height: TITLE.1, weight: TITLE_WEIGHT, ..k.ty.body_medium };
    col()
        .w_full()
        .gap(space::SM)
        .items_center()
        .child(text("Welcome to Ore").font(title).color(k.c.text_base).align(Align::Center).role("heading"))
        .child(
            text("A fast, calm home for all your mail. Add an account to begin.")
                .font(k.ty.body)
                .color(k.c.text_muted)
                .wrap()
                .align(Align::Center)
                .max_w(MEASURE),
        )
}

/// The account most people add, as the one emphasised button, across the column; under it, how
/// it signs in.
fn first_choice<H: AccountsHost>(k: &Kit, offer: Offer) -> El {
    let button = Button::new(format!("Continue with {}", offer.name()))
        .variant(ButtonVariant::Submit)
        .control_size(ControlSize::Large)
        .on_press(move |host: &mut H| add(host, offer))
        .build(k)
        .w_full()
        .key(key(offer));
    let how = text(signs_in(offer)).font(k.ty.caption()).color(k.c.text_muted).wrap().align(Align::Center);
    col().w_full().gap(space::SM).items_center().child(button).child(how)
}

/// Every other kind of account, a row each in one list, under a line that sets them apart from
/// the first choice, where there is one.
fn other_choices<H: AccountsHost>(k: &Kit, offers: &[Offer], after_first: bool) -> El {
    let last = offers.len().saturating_sub(1);
    // Rows fill the list to its edge, their hover rounded as the list's corners are.
    let round = k.radius.lg - LINE;
    let mut list = col().w_full().border(LINE, k.c.border_muted).radius(k.radius.lg).key("welcome-others");
    for (at, &offer) in offers.iter().enumerate() {
        if at > 0 {
            // From where the words start, as a list's lines run.
            let between = el().h(LINE).grow(1.0).fill(k.c.border_muted);
            list = list.child(row().w_full().pl(ROW_INSET + ROW_TILE + ROW_INSET).child(between).a11y_hidden());
        }
        let top = if at == 0 { round } else { 0.0 };
        let bottom = if at == last { round } else { 0.0 };
        list = list.child(other_choice::<H>(k, offer, [top, top, bottom, bottom]));
    }
    let mut choices = col().w_full().gap(space::MD);
    if after_first {
        choices = choices.child(apart(k, "or add another account"));
    }
    choices.child(list)
}

/// A line across the column, `says` in its middle.
fn apart(k: &Kit, says: &str) -> El {
    let line = || el().h(LINE).grow(1.0).fill(k.c.border_muted);
    row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(line())
        .child(text(says.to_owned()).font(k.ty.caption()).color(k.c.text_faint))
        .child(line())
}

/// A kind of account in the list: its glyph on a tile, its name and what it covers, and a chevron;
/// pressed, Add Account opens on its form. `corners` round it where it meets the list's.
fn other_choice<H: AccountsHost>(k: &Kit, offer: Offer, corners: [f32; 4]) -> El {
    let (name, covers) = (offer.name(), covers(offer));
    let tile = el()
        .size(ROW_TILE, ROW_TILE)
        .radius(k.radius.md)
        .fill(k.c.layer_02)
        .center()
        .a11y_hidden()
        .child(icon(glyph(offer), ROW_GLYPH).color(k.c.icon_base));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(name).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .child(text(covers).font(k.ty.caption()).color(k.c.text_muted).truncate());
    let choice = row()
        .w_full()
        .gap(ROW_INSET)
        .padding(ROW_INSET)
        .center_y()
        .corners(corners)
        .focusable(true)
        .role("button")
        .label(format!("{name}, {covers}"))
        .on_press(move |host: &mut H| add(host, offer))
        .child(tile)
        .child(words)
        .child(icon(&icons::DISCLOSURE, ROW_GLYPH).color(k.c.icon_faint).a11y_hidden())
        .key(key(offer));
    k.interactive(choice)
}

/// Where the mail goes, at the foot: kept here, never on servers of Ore's own.
fn foot(k: &Kit) -> El {
    row()
        .gap(space::XS)
        .center_y()
        .child(icon(&icons::LOCK, FOOT_GLYPH).color(k.c.icon_faint).a11y_hidden())
        .child(
            text("Ore keeps your mail on this computer, never on servers of its own.")
                .font(k.ty.caption())
                .color(k.c.text_faint)
                .wrap()
                .shrink(),
        )
        .key("welcome-foot")
}

/// How an account added as `offer` signs in, in a sentence or two, under the first choice.
fn signs_in(offer: Offer) -> String {
    match offer {
        Offer::Web(service) => {
            format!("You’ll sign in on {}’s own page. Ore never sees your password.", service.name())
        }
        Offer::Password(Kind::Gmail) => "You’ll sign in with an app password from your Google Account.".to_owned(),
        Offer::Password(Kind::Icloud) => {
            "You’ll sign in with an app-specific password from your Apple Account.".to_owned()
        }
        Offer::Password(Kind::Imap) => "You’ll enter your provider’s servers and your password.".to_owned(),
    }
}

/// What a row of `offer` covers, in a few words beside its name.
fn covers(offer: Offer) -> &'static str {
    match offer {
        Offer::Web(Service::Google) => "Gmail and Google Workspace",
        Offer::Password(Kind::Gmail) => "Gmail and Google Workspace, with an app password",
        Offer::Password(Kind::Icloud) => "With an app-specific password",
        Offer::Web(Service::Microsoft) => "Outlook.com and Microsoft 365",
        Offer::Password(Kind::Imap) => "Any provider with IMAP and SMTP",
    }
}

/// The glyph a row of `offer` shows.
fn glyph(offer: Offer) -> &'static Icon {
    match offer {
        Offer::Web(Service::Google) | Offer::Password(Kind::Gmail) => &icons::MAIL,
        Offer::Password(Kind::Icloud) => &icons::CLOUD,
        Offer::Web(Service::Microsoft) => &icons::TILES,
        Offer::Password(Kind::Imap) => &icons::SERVER,
    }
}

/// The element key of what adds what is offered: the first choice's button, or its row.
pub(crate) fn key(offer: Offer) -> &'static str {
    match offer {
        Offer::Password(Kind::Icloud) => "welcome-add-icloud",
        Offer::Web(Service::Google) | Offer::Password(Kind::Gmail) => "welcome-add-gmail",
        Offer::Web(Service::Microsoft) => "welcome-add-outlook",
        Offer::Password(Kind::Imap) => "welcome-add-imap",
    }
}
