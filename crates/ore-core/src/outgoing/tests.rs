use jiff::Timestamp;

use super::{DraftId, Stamp};

#[test]
fn a_new_draft_id_is_a_random_uuid() {
    let id = DraftId::random([0xff; 16]);
    assert_eq!(id.as_str(), "ffffffff-ffff-4fff-bfff-ffffffffffff", "version 4, RFC 9562's variant");
    let id = DraftId::random([0; 16]);
    assert_eq!(id.as_str(), "00000000-0000-4000-8000-000000000000");
    let bytes: [u8; 16] = std::array::from_fn(|i| i as u8 * 17);
    assert_eq!(DraftId::random(bytes).as_str(), "00112233-4455-4677-8899-aabbccddeeff");
}

#[test]
fn a_message_id_never_takes_an_unsafe_domain() {
    let stamp = Stamp { date: Timestamp::UNIX_EPOCH, unique: 0x2a };
    for (from, domain) in [
        ("me@icloud.com", "icloud.com"),
        ("me@bücher.example", "xn--bcher-kva.example"),
        ("me@bad domain", "localhost"),
        ("nobody", "localhost"),
        ("a@", "localhost"),
    ] {
        assert_eq!(stamp.message_id(from), format!("0000000000000000000000000000002a@{domain}"), "{from}");
    }
}
