//! A person's face: the logo of the company they write from where there is one, else their
//! initials on a disc of their own colour ([`Tint`]), so a sender is known at a glance down a
//! list before their name is read. Faces are where the window takes its colour: the tokens around
//! them stay quiet.
//!
//! A face stands beside the person's name, which says who they are to assistive technology, so
//! the disc says nothing itself.

use std::hash::{Hash, Hasher};

use rune::{Color, El, Image, SurfaceFit, TextStyle, el, row, text};

use crate::{Scheme, Tint, space};

/// How wide and tall a face is beside a row's lines, and in a message's header.
pub const SIZE: f32 = 5.0 * space::GRID;
/// A face small enough to stand in a line of text.
pub const SMALL: f32 = 3.0 * space::GRID;

/// How thick the ring round a face is, and how far it stands off the disc.
const RING: f32 = 2.0;
const GAP: f32 = 2.0;
/// How much of a logo's disc is left around it, each side: a logo's own edge is often its art.
const LOGO_INSET: f32 = 0.18;
/// How tall a face's initials are, of its size.
const INITIALS: f32 = 0.36;
const INITIALS_WEIGHT: f32 = 600.0;

/// How much of a face in a [`stack`] the next one covers, of its size, and how wide the edge
/// that sets them apart is.
const COVERED: f32 = 0.3;
const EDGE: f32 = 2.0;

/// `faces`, each `size` across, in a row where each covers the edge of the one before, set apart
/// by an edge in the colour of the `ground` they stand on: the people of one conversation, as
/// one group.
pub fn stack(faces: impl IntoIterator<Item = El>, size: f32, ground: Color) -> El {
    let outer = size + 2.0 * EDGE;
    let places = faces.into_iter().enumerate().map(|(at, face)| {
        let place = el().size(outer, outer).radius(outer / 2.0).fill(ground).center().child(face);
        if at == 0 { place } else { place.ml(-(size * COVERED + EDGE)) }
    });
    row().center_y().a11y_hidden().children(places)
}

/// The logo a face is to show, told from another by which picture it is and whether it has come: what a
/// view kept by [`rune::memo`] says of the faces in it.
#[derive(Clone, Copy)]
pub struct Logo<'a>(pub Option<&'a Image>);

impl Hash for Logo<'_> {
    fn hash<Into: Hasher>(&self, into: &mut Into) {
        self.0.map(|logo| (logo.id(), logo.is_ready(), logo.error().is_some())).hash(into);
    }
}

/// A face being put together: `Face::new("NC").tint(tint).logo(logo).size(face::SMALL).build(scheme)`.
#[derive(Clone, Copy)]
pub struct Face<'a> {
    initials: &'a str,
    logo: Option<&'a Image>,
    tint: Option<Tint>,
    size: f32,
    ringed: bool,
}

impl<'a> Face<'a> {
    /// The face of a person with these `initials`, [`SIZE`] across, on a quiet disc.
    pub fn new(initials: &'a str) -> Self {
        Self { initials, logo: None, tint: None, size: SIZE, ringed: false }
    }

    /// Their company's logo, which stands in for the initials once it is decoded.
    pub fn logo(mut self, logo: Option<&'a Image>) -> Self {
        self.logo = logo.filter(|logo| logo.is_ready() && logo.error().is_none());
        self
    }

    /// The colours of their own the disc and the initials take.
    pub fn tint(mut self, tint: Tint) -> Self {
        self.tint = Some(tint);
        self
    }

    /// How wide and tall it is, in points.
    pub fn size(mut self, points: f32) -> Self {
        self.size = points.max(0.0);
        self
    }

    /// Rings it, where `ringed`, in the scheme's signal: something of theirs waits for the person.
    pub fn ringed(mut self, ringed: bool) -> Self {
        self.ringed = ringed;
        self
    }

    pub fn build(self, scheme: &Scheme) -> El {
        let k = &scheme.kit;
        let size = self.size;
        let disc = el().size(size, size).radius(size / 2.0).a11y_hidden();
        let disc = match (self.logo, self.tint) {
            // On its own white disc, ringed so it holds its edge on a white page.
            (Some(logo), _) => disc
                .fill(scheme.logo_ground)
                .border(1.0, k.c.border_muted)
                .padding(size * LOGO_INSET)
                .child(el().w_full().h_full().pixels_fit(logo.pixels(), SurfaceFit::Fit)),
            (None, Some(tint)) => disc.fill(tint.fill).center().child(self.letters(tint.ink)),
            (None, None) => disc.fill(k.c.layer_02).center().child(self.letters(k.c.text_muted)),
        };
        if !self.ringed {
            return disc;
        }
        // Round the disc, off its edge: it takes no room, so a ringed face stands where a plain
        // one does.
        let reach = -(RING + GAP);
        let ring = el()
            .pin(Some(reach), Some(reach), Some(reach), Some(reach))
            .radius(size / 2.0 - reach)
            .border(RING, scheme.signal)
            .a11y_hidden();
        disc.child(ring)
    }

    /// Their initials, as large as the disc asks.
    fn letters(self, ink: Color) -> El {
        let style = TextStyle::new((self.size * INITIALS).round(), INITIALS_WEIGHT);
        text(self.initials.to_owned()).font(style).color(ink)
    }
}

#[cfg(test)]
mod tests;
