use super::*;

#[test]
fn each_kind_of_picture_is_known_by_how_it_starts() {
    for (bytes, mime_type) in [
        (&b"\x89PNG\r\n\x1a\n\0"[..], "image/png"),
        (b"\xff\xd8\xff\xe0JFIF", "image/jpeg"),
        (b"GIF89a....", "image/gif"),
        (b"GIF87a....", "image/gif"),
        (b"RIFF\x10\0\0\0WEBPVP8 ", "image/webp"),
        (b"\0\0\0\x1cftypavif\0\0", "image/avif"),
        (b"\0\0\0\x24ftypheic\0\0\0\0mif1heic", "image/heic"),
        (b"\0\0\0\x24ftypmif1\0\0\0\0mif1heic", "image/heic"),
        (b"BM\x36\0\0\0", "image/bmp"),
        (b"\0\0\x01\0\x01\0", "image/x-icon"),
        (br#"<svg xmlns="http://www.w3.org/2000/svg"/>"#, "image/svg+xml"),
        (b"<svg/>", "image/svg+xml"),
        (
            b"\xef\xbb\xbf <?xml version=\"1.0\"?>\n<!-- logo -->\n<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"x\">\n<svg>",
            "image/svg+xml",
        ),
    ] {
        assert_eq!(picture_type(bytes), Some(mime_type));
    }
}

#[test]
fn bytes_that_are_no_picture_have_no_kind() {
    for bytes in [
        &b""[..],
        b"<html><script>steal()</script>",
        b"<!DOCTYPE html><svg>",
        b"<svgx>",
        b"<?xml version=\"1.0\"?><html/>",
        b"<!-- never ends <svg>",
        b"RIFF\x10\0\0\0WAVEfmt ",
        b"\0\0\0\x18ftypmp42",
        b"%PDF-1.7",
        b"\x89PNG",
    ] {
        assert_eq!(picture_type(bytes), None, "{:?}", String::from_utf8_lossy(bytes));
    }
}
