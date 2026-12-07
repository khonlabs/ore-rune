use super::*;

#[test]
fn hex_values_decode_as_runes_parser_does() {
    for (value, text) in [(0xD2460F, "#D2460F"), (0xE85A28, "#E85A28"), (0x161616, "#161616")] {
        assert_eq!(srgb(value), rune::color::hex(text).unwrap());
    }
}

#[test]
fn popovers_close_on_escape_in_either_appearance() {
    let theme = Theme::ore();
    for contrast in [Contrast::Standard, Contrast::Increased] {
        assert!(theme.scheme(false, contrast).kit.popover_escape && theme.scheme(true, contrast).kit.popover_escape);
    }
}

#[test]
fn more_contrast_brings_muted_words_and_edges_closer_to_the_ink() {
    let theme = Theme::ore();
    for dark in [false, true] {
        let (standard, increased) = (theme.scheme(dark, Contrast::Standard), theme.scheme(dark, Contrast::Increased));
        assert_eq!((standard.contrast, increased.contrast), (Contrast::Standard, Contrast::Increased));
        let (c, more) = (&standard.kit.c, &increased.kit.c);
        assert_eq!(more.text_base, c.text_base, "the ink stays");
        assert_eq!(more.bg_base, c.bg_base, "and the page");
        assert_eq!(increased.signal, standard.signal, "and the signal");
        assert_ne!(more.text_muted, c.text_muted);
        assert_ne!(more.border_base, c.border_base);
    }
}
