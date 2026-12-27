use super::*;

fn undrawn(declarations: &[(&str, &str)]) -> bool {
    let mut undrawn = Undrawn::default();
    for (property, value) in declarations {
        undrawn.note(property, value);
    }
    !undrawn.is_empty()
}

#[test]
fn what_a_browser_shows_and_ore_leaves_out_is_noted() {
    for declared in [
        ("transform", "rotate(-4deg)"),
        ("transform", "translate(-50%, -50%)"),
        ("transform", "scale(1) skewx(.5deg)"),
        ("transform", "matrix(1, 0, 0, 1, 0, 0)"),
        ("rotate", "45deg"),
        ("writing-mode", "vertical-rl"),
        ("columns", "2 auto"),
        ("column-width", "180px"),
        ("text-shadow", "0 1px 2px rgba(0, 0, 0, .4)"),
        ("text-stroke", "1px #000"),
        ("outline", "2px solid #f80"),
        ("filter", "grayscale(100%)"),
        ("mix-blend-mode", "multiply"),
        ("clip-path", "polygon(0 0, 100% 0, 50% 100%)"),
        ("mask-image", "linear-gradient(#000, transparent)"),
        ("border-image", "linear-gradient(red, blue) 1"),
        ("aspect-ratio", "16 / 9"),
    ] {
        assert!(undrawn(&[declared]), "{declared:?}");
    }
}

#[test]
fn what_shows_alike_either_way_is_not() {
    for declared in [
        ("color", "red"),
        ("text-decoration", "none"),
        ("transform", "none"),
        ("transform", "translatez(0)"),
        ("transform", "translate3d(0, 0, 0) rotate(0deg) scale(1, 1.0)"),
        ("scale", "1"),
        ("writing-mode", "horizontal-tb"),
        ("column-count", "1"),
        ("columns", "auto"),
        ("text-shadow", "none"),
        ("outline", "0"),
        ("outline", "none"),
        ("filter", "alpha(opacity=100)"),
        ("filter", "progid:dximagetransform.microsoft.gradient(startcolorstr='#80000000', endcolorstr='#80000000')"),
        ("mix-blend-mode", "normal"),
        ("mask", "none"),
        ("aspect-ratio", "auto"),
    ] {
        assert!(!undrawn(&[declared]), "{declared:?}");
    }
    assert!(!undrawn(&[("outline", "1px solid red"), ("outline", "none")]), "the last wins");
    assert!(undrawn(&[("text-shadow", "0 1px red"), ("outline", "none")]), "of its own property alone");
}
