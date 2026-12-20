use super::super::{Block, Text};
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
        Block::Quote(vec![paragraph("Lunch tomorrow?")]),
    ];
    Document::new(blocks, Vec::new()).approximating(kinds.iter().copied().collect())
}

#[test]
fn automatic_shows_the_original_of_a_page_its_drawing_only_comes_near() {
    for kind in [Positioned, Floated, Grid, Gradient, StylesCut, NestingCut, PicturesCut] {
        assert_eq!(LayoutChoice::Automatic.layout(&page(&[kind])), Layout::Original, "{kind:?}");
    }
}

#[test]
fn automatic_draws_a_page_drawn_as_it_asks() {
    assert_eq!(LayoutChoice::Automatic.layout(&page(&[])), Layout::Drawn);
}

#[test]
fn automatic_draws_a_reply_ore_trims_however_its_page_is_laid_out() {
    assert_eq!(LayoutChoice::Automatic.layout(&reply(&[Floated, Grid])), Layout::Drawn);
}

#[test]
fn a_layout_picked_for_every_message_is_kept_whatever_the_page() {
    for document in [page(&[]), page(&[Grid]), reply(&[]), reply(&[Positioned])] {
        assert_eq!(LayoutChoice::Original.layout(&document), Layout::Original);
        assert_eq!(LayoutChoice::Drawn.layout(&document), Layout::Drawn);
    }
}

#[test]
fn approximations_hold_each_kind_once() {
    let mut kinds = Approximations::default();
    assert!(kinds.is_empty());
    kinds.insert(Floated);
    kinds.insert(Floated);
    assert_eq!(kinds, [Floated].into_iter().collect());
    assert!(kinds.contains(Floated) && !kinds.contains(Grid));
    let both = kinds.union([Grid].into_iter().collect());
    assert!(both.contains(Floated) && both.contains(Grid) && !both.contains(Gradient));
}

#[test]
fn a_page_read_in_both_schemes_comes_near_in_what_either_reading_does() {
    let light = page(&[Floated]);
    let dark = page(&[Gradient]).drawn_in(super::super::ColorScheme::Dark);
    let document = light.with_dark(dark);
    let both: Approximations = [Floated, Gradient].into_iter().collect();
    assert_eq!(document.approximations(), both);
    assert_eq!(document.in_window(super::super::ColorScheme::Dark).approximations(), both);
}
