use super::DraftId;

#[test]
fn a_new_draft_id_is_a_random_uuid() {
    let id = DraftId::random([0xff; 16]);
    assert_eq!(id.as_str(), "ffffffff-ffff-4fff-bfff-ffffffffffff", "version 4, RFC 9562's variant");
    let id = DraftId::random([0; 16]);
    assert_eq!(id.as_str(), "00000000-0000-4000-8000-000000000000");
    let bytes: [u8; 16] = std::array::from_fn(|i| i as u8 * 17);
    assert_eq!(DraftId::random(bytes).as_str(), "00112233-4455-4677-8899-aabbccddeeff");
}
