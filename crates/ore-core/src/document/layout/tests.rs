use super::super::{Block, ColorScheme, Px, Text, Window, Windows};
use super::*;
use Approximation::*;

fn paragraph(content: &str) -> Block {
    Block::Paragraph(Text::plain(content))
}

/// A page of a line, whose drawing comes near it in `kinds`.
fn page(kinds: &[Approximation]) -> Document {
    Document::new(vec![paragraph("Your order is on its way.")], Vec::new())
        .approximating(kinds.iter().copied().collect())
}

/// A reply over the history it quotes, whose drawing comes near it in `kinds`.
fn reply(kinds: &[Approximation]) -> Document {
    let blocks = vec![
        paragraph("Noon works for me."),
        paragraph("On Mon, 7 Dec 2026 at 09:41, Ploy Srisuk <ploy@ore.example> wrote:"),
        Block::quote(vec![paragraph("Lunch tomorrow?")]),
    ];
    Document::new(blocks, Vec::new()).approximating(kinds.iter().copied().collect())
}

#[test]
fn automatic_shows_the_original_of_a_page_its_drawing_only_comes_near() {
    for kind in [StylesCut, NestingCut, PicturesCut] {
        assert_eq!(LayoutChoice::Automatic.layout(&page(&[kind])), Layout::Original, "{kind:?}");
    }
}

#[test]
fn automatic_draws_a_page_drawn_as_it_asks() {
    assert_eq!(LayoutChoice::Automatic.layout(&page(&[])), Layout::Drawn);
}

#[test]
fn automatic_draws_a_reply_ore_trims_however_large_its_page_is() {
    assert_eq!(LayoutChoice::Automatic.layout(&reply(&[StylesCut, NestingCut])), Layout::Drawn);
}

#[test]
fn a_layout_picked_for_every_message_is_kept_whatever_the_page() {
    for document in [page(&[]), page(&[NestingCut]), reply(&[]), reply(&[PicturesCut])] {
        assert_eq!(LayoutChoice::Original.layout(&document), Layout::Original);
        assert_eq!(LayoutChoice::Drawn.layout(&document), Layout::Drawn);
    }
}

#[test]
fn approximations_hold_each_kind_once() {
    let mut kinds = Approximations::default();
    assert!(kinds.is_empty());
    kinds.insert(StylesCut);
    kinds.insert(StylesCut);
    assert_eq!(kinds, [StylesCut].into_iter().collect());
    assert!(kinds.contains(StylesCut) && !kinds.contains(NestingCut));
    let both = kinds.union([NestingCut].into_iter().collect());
    assert!(both.contains(StylesCut) && both.contains(NestingCut) && !both.contains(PicturesCut));
}

#[test]
fn a_page_read_apart_comes_near_in_what_any_reading_does() {
    let light = page(&[StylesCut]);
    let dark = page(&[PicturesCut]).drawn_in(ColorScheme::Dark);
    let document =
        light.with_readings(vec![(Windows { scheme: Some(ColorScheme::Dark), from: Px::ZERO, to: None }, dark)]);
    let both: Approximations = [StylesCut, PicturesCut].into_iter().collect();
    assert_eq!(document.approximations(), both);
    assert_eq!(document.in_window(Window::wide(ColorScheme::Dark)).approximations(), both);
}
