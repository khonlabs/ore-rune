use super::*;

fn qp(encoded: &str) -> Vec<u8> {
    decode_quoted_printable(encoded.as_bytes(), QpMode::Body)
}

/// `text` with every line break (LF or CRLF) as CRLF: what an encoded body decodes back to. A lone
/// CR is not a line break.
fn crlf(text: &str) -> Vec<u8> {
    text.replace("\r\n", "\n").replace('\n', "\r\n").into_bytes()
}

/// Lines of at most 76 characters, printable ASCII only, and no whitespace a relay could strip
/// from a line's end.
fn assert_well_formed(encoded: &str) {
    for line in encoded.split("\r\n") {
        assert!(line.len() <= 76, "{}-octet line", line.len());
        assert!(line.bytes().all(|b| b == b'\t' || (0x20..=0x7E).contains(&b)), "{line:?}");
        assert!(!line.ends_with([' ', '\t']), "whitespace ends {line:?}");
    }
}

#[test]
fn base64_decodes_sloppy_mail() {
    assert_eq!(decode_base64(b"JVBERi0x\r\nLjQ="), b"%PDF-1.4");
    // Chunks padded separately and glued together decode as written.
    assert_eq!(decode_base64(b"QQ==QQ=="), b"AA");
    // A cut-off tail keeps its whole bytes; a lone sextet is less than one.
    assert_eq!(decode_base64(b"QUJDRA"), b"ABCD");
    assert_eq!(decode_base64(b"QUJDR"), b"ABC");
    // Junk between the characters is skipped.
    assert_eq!(decode_base64(b"QU!J D\nRA=="), b"ABCD");
}

/// What a virus scanner or a list adds under a file's base64 is not part of the file.
#[test]
fn a_footer_below_base64_is_not_part_of_the_file() {
    let file = decode_base64(b"UEsDBBQAAAAIAA==");
    let footer = "\r\n\r\n_______________________________\r\nThis email was scanned by Example AV.\r\n";
    assert_eq!(decode_base64(format!("UEsDBBQAAAAIAA=={footer}").as_bytes()), file);
    // Chunks padded apart go on, indented or not.
    assert_eq!(decode_base64(b"QQ==\r\n\r\n  QQ==\r\n"), b"AA");
}

#[test]
fn base64_counts_match_decoding() {
    for encoded in [
        "JVBERi0x\r\nLjQ=",
        "QQ==QQ==",
        "QUJD",
        "QUJ",
        "QU",
        "Q",
        "",
        "QU!J D\nRA==",
        "4LiB4Liy4Lij",
        "QQ==\r\nScanned by Example AV.",
    ] {
        let bytes = encoded.as_bytes();
        assert_eq!(TransferEncoding::Base64.decoded_len(bytes), decode_base64(bytes).len(), "{encoded:?}");
    }
    let qp_body = b"caf=C3=A9 soft=\r\nbreak";
    assert_eq!(TransferEncoding::QuotedPrintable.decoded_len(qp_body), qp(std::str::from_utf8(qp_body).unwrap()).len());
    assert_eq!(TransferEncoding::Identity.decoded_len(b"plain"), 5);
}

#[test]
fn base64_round_trips_in_76_column_lines() {
    let data: Vec<u8> = (0..=255).cycle().take(1_000).collect();
    let encoded = encode_base64_lines(&data);
    assert!(encoded.split("\r\n").all(|line| line.len() <= 76));
    assert!(!encoded.ends_with("\r\n"));
    assert_eq!(decode_base64(encoded.as_bytes()), data);
    assert_eq!(encode_base64_lines(b""), "");
}

#[test]
fn base64url_decodes_padded_and_unpadded() {
    let data = [0xFB, 0xFF, 0xFE, 0x00, 0x41];
    assert_eq!(decode_base64_url(b"-__-AEE"), data);
    assert_eq!(decode_base64_url(b"-__-AEE="), data);
}

#[test]
fn encodings_are_named_without_case() {
    assert_eq!(TransferEncoding::from_header(Some(" Base64 ")), TransferEncoding::Base64);
    assert_eq!(TransferEncoding::from_header(Some("Quoted-Printable")), TransferEncoding::QuotedPrintable);
    assert_eq!(TransferEncoding::from_header(Some("8bit")), TransferEncoding::Identity);
    assert_eq!(TransferEncoding::from_header(None), TransferEncoding::Identity);
}

/// Some mailers write more than the one word an encoding is.
#[test]
fn an_encoding_is_named_whatever_stands_around_it() {
    for value in ["base64;", "\"base64\"", "base64 (RFC 2045)", "Base64\t"] {
        assert_eq!(TransferEncoding::from_header(Some(value)), TransferEncoding::Base64, "{value:?}");
    }
}

#[test]
fn soft_breaks_survive_trailing_whitespace() {
    assert_eq!(qp("soft=  \r\nbreak"), b"softbreak");
    assert_eq!(qp("soft=\t\nbreak"), b"softbreak");
    assert_eq!(qp("end= \t"), b"end");
    assert_eq!(qp("a =3D b"), b"a = b");
    // An `=` that escapes nothing is kept.
    assert_eq!(qp("100% =ZZ ="), b"100% =ZZ =");
    assert_eq!(decode_quoted_printable(b"Hello_World=21", QpMode::Header), b"Hello World!");
    assert_eq!(qp("Hello_World"), b"Hello_World");
}

#[test]
fn quoted_printable_encodes_as_mail_expects() {
    assert_eq!(encode_quoted_printable(""), "");
    assert_eq!(encode_quoted_printable("plain"), "plain");
    assert_eq!(encode_quoted_printable("a = b\n\nc"), "a =3D b\r\n\r\nc");
    assert_eq!(encode_quoted_printable("trailing space \nnext\t"), "trailing space=20\r\nnext=09");
    assert_eq!(encode_quoted_printable("ก"), "=E0=B8=81");
    assert_eq!(encode_quoted_printable("a\rb"), "a=0Db");
    assert_eq!(encode_quoted_printable("a\r\r\nb"), "a=0D\r\nb");
    assert_eq!(encode_quoted_printable(&"x".repeat(80)), format!("{}=\r\n{}", "x".repeat(75), "x".repeat(5)));
}

#[test]
fn quoted_printable_round_trips_thai() {
    let thai = "สวัสดีครับ ทุกท่าน ขอบคุณสำหรับรายงานประจำสัปดาห์ที่ส่งมาเมื่อวานนี้ครับ";
    for text in [
        thai.to_owned(),
        thai.repeat(20),
        format!("บรรทัดแรก\nline two with trailing space \n{}", "x".repeat(120)),
        "ราคา = 100 บาท\t\nแท็บท้ายบรรทัด\t".to_owned(),
        "> quoted line\r\n> สวัสดี\r\n\r\nend".to_owned(),
        "emoji 👋🏽 and = signs ==".to_owned(),
    ] {
        let encoded = encode_quoted_printable(&text);
        assert_well_formed(&encoded);
        assert_eq!(qp(&encoded), crlf(&text), "{text:?}");
    }
}

#[test]
fn quoted_printable_round_trips_arbitrary_text() {
    let alphabet = ["a", "Z", "0", " ", "\t", "\n", "\r\n", "\r", "=", ".", "ก", "ำ", "😀", "é", "~", "_"];
    let mut random = SplitMix(0x5EED);
    for _ in 0..300 {
        let length = random.below(200);
        let text: String = (0..length).map(|_| alphabet[random.below(alphabet.len())]).collect();
        let encoded = encode_quoted_printable(&text);
        assert_well_formed(&encoded);
        assert_eq!(qp(&encoded), crlf(&text), "{text:?}");
    }
}

#[test]
fn hostile_input_decodes_in_one_pass() {
    // Quadratic work would not finish here in a debug build.
    let equals = "=".repeat(1 << 20);
    assert_eq!(qp(&equals).len(), 1 << 20);
    let junk = "!".repeat(1 << 20);
    assert!(decode_base64(junk.as_bytes()).is_empty());
}

/// SplitMix64, so a failing case can be replayed.
struct SplitMix(u64);

impl SplitMix {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE5_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        usize::try_from((z ^ (z >> 31)) % bound as u64).unwrap()
    }
}
