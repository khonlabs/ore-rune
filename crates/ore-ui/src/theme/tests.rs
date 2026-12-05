use super::*;

#[test]
fn hex_values_decode_as_runes_parser_does() {
    for (value, text) in [(0xD2460F, "#D2460F"), (0xE85A28, "#E85A28"), (0x161616, "#161616")] {
        assert_eq!(srgb(value), rune::color::hex(text).unwrap());
    }
}
