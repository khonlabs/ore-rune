//! How an event looks wherever it is drawn, by Google Calendar's conventions: a tinted fill with a
//! solid edge once it is on the person's calendar, an outline while an invitation waits for an
//! answer, stripes for "maybe", struck through when declined, faded once it is over. What fades is
//! its colour alone: its words go quiet, never faint, so last week reads as well as next. Where
//! the system asks for more contrast, nothing fades and every event is outlined, so its shape
//! stands out from the grid whatever its fill.

use std::sync::LazyLock;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ore_calendar::calendar::{Calendar, Swatch};
use ore_calendar::event::{Event, Kind, Response, Status};
use ore_calendar::occurrence::Occurrence;
use ore_calendar::permissions::Permissions;
use ore_calendar::store::CalendarStore;
use ore_ui::{Contrast, Scheme, icons, srgb};
use rune::color::{srgb_decode, srgb_encode};
use rune::{Color, El, Icon, Pixels};
use rune_kit::Kit;

use crate::CalendarHost;

/// How strongly an event's tint fills it: its colour, faint, under text that stays readable on the
/// palest of them in a dark window.
pub(crate) const FILL: f32 = 0.2;
/// How strongly a picked one's does: as twice over.
const STRONG_FILL: f32 = 1.0 - (1.0 - FILL) * (1.0 - FILL);
/// How much of its colour an event keeps once it steps back ([`Look::steps_back`]).
const FADED: f32 = 0.5;

/// The person's answer to an event, as it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Their own event, or an invitation they accepted.
    Confirmed,
    /// An invitation without an answer yet.
    Awaiting,
    /// Answered "maybe", or marked tentative by its organizer.
    Maybe,
    Declined,
}

impl Answer {
    pub(crate) fn of(event: &Event) -> Self {
        match event.my_response() {
            Some(Response::NeedsAction) => Self::Awaiting,
            Some(Response::Tentative) => Self::Maybe,
            Some(Response::Declined) => Self::Declined,
            Some(Response::Accepted) | None if event.status == Status::Tentative => Self::Maybe,
            Some(Response::Accepted) | None => Self::Confirmed,
        }
    }
}

/// An event as it is drawn.
#[derive(Clone, Debug)]
pub(crate) struct Look {
    pub tint: Color,
    pub answer: Answer,
    /// It has ended.
    pub past: bool,
    pub picked: bool,
    /// The person may read what it says besides when it is: its calendar shows them more than free
    /// and busy times.
    pub readable: bool,
    /// What its title says: its own, [`UNTITLED`], or "Busy" where only free and busy times can
    /// be seen.
    pub title: String,
    /// The name of the calendar it is on.
    pub calendar: String,
    /// What kind of time it is, for the few kinds with a mark of their own.
    pub symbol: Option<&'static Icon>,
    /// The contrast the window is drawn at.
    pub contrast: Contrast,
}

/// What an event without a title is called.
pub(crate) const UNTITLED: &str = "(No title)";

/// When events that ended by then show faded: now, while the person dims past events; else
/// never.
pub(crate) fn faded_before<H: CalendarHost>(host: &H) -> Option<Timestamp> {
    host.calendar_choices().dim_past.then(|| host.calendar_half().now())
}

impl Look {
    /// How `occurrence` looks, read in `zone`, in a window drawn with `scheme`: faded when it ended
    /// by `faded_before` ([`faded_before`]).
    pub(crate) fn new(
        occurrence: &Occurrence,
        store: &CalendarStore,
        zone: &TimeZone,
        faded_before: Option<Timestamp>,
        picked: bool,
        scheme: &Scheme,
    ) -> Self {
        let event = &occurrence.event;
        let calendar = store.calendar(event.calendar);
        let readable = calendar.is_some_and(|calendar| Permissions::of(event, calendar).see_details);
        let title = if !readable {
            "Busy".to_owned()
        } else if event.title.trim().is_empty() {
            UNTITLED.to_owned()
        } else {
            event.title.clone()
        };
        Self {
            tint: tint(event, store, scheme.kit.dark),
            answer: Answer::of(event),
            past: faded_before.is_some_and(|now| occurrence.time.window(zone).end <= now),
            picked,
            readable,
            title,
            calendar: calendar.map(|calendar| calendar.title().to_owned()).unwrap_or_default(),
            symbol: symbol(&event.kind),
            contrast: scheme.contrast,
        }
    }

    /// Past events and declined ones step back, unless picked, or where the system asks for more
    /// contrast: fading would cost what was asked for, and a declined event is still struck
    /// through.
    pub(crate) fn steps_back(&self) -> bool {
        let full = self.picked || self.contrast == Contrast::Increased;
        !full && (self.past || self.answer == Answer::Declined)
    }

    /// The colour of its title: the page's text, as quiet as what else it says once it steps back.
    pub(crate) fn ink(&self, kit: &Kit) -> Color {
        if self.steps_back() { kit.c.text_muted } else { kit.c.text_base }
    }

    /// The colour of what else it says, its time and its place: quieter than its title, but not on
    /// the stronger ground of a picked one.
    pub(crate) fn quiet_ink(&self, kit: &Kit) -> Color {
        if self.picked { kit.c.text_base } else { kit.c.text_muted }
    }

    /// The colour of its edge, its outline and its dot: the tint, fainter once it steps back.
    pub(crate) fn mark(&self) -> Color {
        self.tint.alpha(self.strength())
    }

    /// How much of its colour it shows.
    fn strength(&self) -> f32 {
        if self.steps_back() { FADED } else { 1.0 }
    }

    /// Whether it carries a solid edge of its tint: once it is on the person's calendar.
    pub(crate) fn has_edge(&self) -> bool {
        matches!(self.answer, Answer::Confirmed | Answer::Maybe)
    }

    /// How strongly its tint fills it.
    fn fill(&self) -> f32 {
        let fill = match (self.answer, self.picked) {
            (Answer::Confirmed, false) => FILL,
            (Answer::Confirmed, true) => STRONG_FILL,
            (Answer::Awaiting | Answer::Declined | Answer::Maybe, false) => 0.0,
            (Answer::Awaiting | Answer::Declined | Answer::Maybe, true) => FILL,
        };
        fill * self.strength()
    }

    /// Paints `shape` as the event's ground on `page`: the tint, faint, for a confirmed event;
    /// the page for an invitation not answered yet, which has only its outline; the page striped
    /// with the tint for "maybe"; nothing for one declined, whose outline stands empty on the hours
    /// it leaves free. A picked event is filled more strongly, and outlined; so is every event,
    /// more thinly, where the system asks for more contrast. All of it fainter once the event steps
    /// back.
    pub(crate) fn paint(&self, shape: El, page: Color) -> El {
        let ground = over(page, self.tint, self.fill());
        let mut shape = match self.answer {
            Answer::Declined if !self.picked => shape,
            Answer::Maybe => striped(shape.fill(ground), self.tint.alpha(FILL * self.strength())),
            Answer::Confirmed | Answer::Awaiting | Answer::Declined => shape.fill(ground),
        };
        if self.picked {
            shape = shape.border(2.0, self.mark());
        } else if matches!(self.answer, Answer::Awaiting | Answer::Declined) || self.contrast == Contrast::Increased {
            shape = shape.border(1.0, self.mark());
        }
        shape
    }
}

/// `shape` striped in `tint`: a "maybe", or a day Find a Time can't see.
pub(crate) fn striped(shape: El, tint: Color) -> El {
    shape.pixels_tile(&STRIPES, [STRIPE_PERIOD; 2]).pixels_tint(tint)
}

/// `tint` laid over `page` at `alpha`, as one opaque colour, blended as a person sees colours (in
/// sRGB, not linear light), so the hour lines behind an event don't show through it.
fn over(page: Color, tint: Color, alpha: f32) -> Color {
    let blend = |under: f32, above: f32| srgb_decode(srgb_encode(under) * (1.0 - alpha) + srgb_encode(above) * alpha);
    Color { r: blend(page.r, tint.r), g: blend(page.g, tint.g), b: blend(page.b, tint.b), a: 1.0 }
}

/// The mark of an event's kind: away from the office, kept for focus, or a birthday.
pub(crate) fn symbol(kind: &Kind) -> Option<&'static Icon> {
    match kind {
        Kind::OutOfOffice(_) => Some(&icons::AWAY),
        Kind::FocusTime(_) => Some(&icons::FOCUS),
        Kind::Birthday => Some(&icons::BIRTHDAY),
        Kind::Standard | Kind::WorkingLocation(_) | Kind::FromMail | Kind::Other(_) => None,
    }
}

/// An event's colour: its own, from its account's palette, else its calendar's.
pub(crate) fn tint(event: &Event, store: &CalendarStore, dark: bool) -> Color {
    let calendar = store.calendar(event.calendar);
    let own = event.color.as_deref().and_then(|color| {
        let account = store.account(calendar?.account)?;
        account.palette.events.get(color).and_then(|swatch| swatch_tint(swatch, dark))
    });
    match (own, calendar) {
        (Some(own), _) => own,
        (None, Some(calendar)) => calendar_tint(calendar, dark),
        (None, None) => shown(srgb(DEFAULT_BLUE), dark),
    }
}

/// An event colour of a calendar's palette as the window shows it ([`shown`]); None when it
/// can't be read.
pub(crate) fn swatch_tint(swatch: &Swatch, dark: bool) -> Option<Color> {
    rune::color::hex(&swatch.background).map(|color| shown(color, dark))
}

/// The colour Google gives a calendar that has none of its own.
const DEFAULT_BLUE: u32 = 0x9FC6E7;

/// A calendar's colour as the window shows it ([`shown`]): its own, else the blue Google gives a
/// calendar by default.
pub(crate) fn calendar_tint(calendar: &Calendar, dark: bool) -> Color {
    let own = calendar.background.as_deref().and_then(rune::color::hex);
    shown(own.unwrap_or_else(|| srgb(DEFAULT_BLUE)), dark)
}

/// A calendar colour as a window shows it: kept as it is on a dark window, deepened on a light
/// one. Google's calendar colours are pastels made for white text on its old web pages: as an
/// edge or a dot on a light window they wash out, so there they are given more saturation and less
/// brightness. A grey, which has no hue to deepen, stays a grey and is darkened further instead.
fn shown(color: Color, dark: bool) -> Color {
    if dark {
        return color;
    }
    let (hue, saturation, brightness) = hsb([srgb_encode(color.r), srgb_encode(color.g), srgb_encode(color.b)]);
    let deepened = saturation.max((2.0 * saturation).min(DEEP));
    let brightest = BRIGHTEST_GREY + (BRIGHTEST - BRIGHTEST_GREY) * (deepened / DEEP).min(1.0);
    let [r, g, b] = rgb(hue, deepened, brightness.min(brightest));
    Color { r: srgb_decode(r), g: srgb_decode(g), b: srgb_decode(b), a: 1.0 }
}

/// How saturated a pastel is made on a light window, at least.
const DEEP: f32 = 0.55;
/// The brightest a colour stays on a light window, and a grey, which has its brightness alone to
/// stand out by.
const BRIGHTEST: f32 = 0.78;
const BRIGHTEST_GREY: f32 = 0.6;

/// Hue (0 to 6, by sixths of the wheel), saturation and brightness of an sRGB colour.
fn hsb([r, g, b]: [f32; 3]) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let range = max - r.min(g).min(b);
    let hue = if range <= f32::EPSILON {
        0.0
    } else if max == r {
        ((g - b) / range).rem_euclid(6.0)
    } else if max == g {
        (b - r) / range + 2.0
    } else {
        (r - g) / range + 4.0
    };
    let saturation = if max <= f32::EPSILON { 0.0 } else { range / max };
    (hue, saturation, max)
}

/// The sRGB colour of a hue (0 to 6), saturation and brightness.
fn rgb(hue: f32, saturation: f32, brightness: f32) -> [f32; 3] {
    let channel = |n: f32| {
        let k = (n + hue).rem_euclid(6.0);
        brightness - brightness * saturation * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [channel(5.0), channel(3.0), channel(1.0)]
}

/// How far apart the stripes of a "maybe" are, along the event's edge, in points.
const STRIPE_PERIOD: f32 = 8.0;

/// Pixels to a point in the stripes' tile, for crisp edges on a Retina display.
const STRIPE_SCALE: u32 = 2;

/// One tile of the stripes across a "maybe", which the event tints and repeats over its ground.
static STRIPES: LazyLock<Pixels> = LazyLock::new(|| {
    let side = STRIPE_PERIOD as u32 * STRIPE_SCALE;
    let rgba = (0..side).flat_map(|y| (0..side).flat_map(move |x| [255, 255, 255, stripe_alpha(x, y, side)])).collect();
    Pixels::from_rgba(side, side, rgba)
});

/// How much of pixel (`x`, `y`) of a tile `side` pixels square the stripes cover, as an alpha:
/// diagonal bands, rising to the right, half a tile wide. Their edges are smoothed, and meet the
/// next tile's without a seam.
fn stripe_alpha(x: u32, y: u32, side: u32) -> u8 {
    let period = side as f32;
    let band = period / 2.0;
    // How far along the edge the pixel's centre is, within its period: a band runs where that is
    // under `band`, and x + y steps √2 for each pixel across the band.
    let along = (x as f32 + y as f32 + 1.0).rem_euclid(period);
    let inside = if along < band { along.min(band - along) } else { -(along - band).min(period - along) };
    let coverage = (inside / std::f32::consts::SQRT_2 + 0.5).clamp(0.0, 1.0);
    (coverage * 255.0).round() as u8
}

#[cfg(test)]
mod tests;
