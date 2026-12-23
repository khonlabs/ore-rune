use super::*;

const MESSAGE: &[u8] = b"Content-Type: text/plain\r\n\r\nSigned.\r\n";

/// An element of a length written out, as DER writes it.
fn definite(tag: u8, inside: &[u8]) -> Vec<u8> {
    let length = u32::try_from(inside.len()).unwrap().to_be_bytes();
    let length = &length[length.iter().position(|&digit| digit != 0).unwrap_or(3)..];
    match length {
        &[length @ 0..0x80] => [&[tag, length][..], inside].concat(),
        _ => [&[tag, 0x80 | u8::try_from(length.len()).unwrap()][..], length, inside].concat(),
    }
}

/// An element only its end says the length of, as a program writes one it doesn't know the end of.
fn indefinite(tag: u8, inside: &[u8]) -> Vec<u8> {
    [&[tag, 0x80][..], inside, &[END, 0]].concat()
}

/// A signature holding `octets`, or none, each element around them written by `element`.
fn signature(element: fn(u8, &[u8]) -> Vec<u8>, octets: &[u8]) -> Vec<u8> {
    let held = if octets.is_empty() { Vec::new() } else { element(TAGGED, octets) };
    let held = element(SEQUENCE, &[definite(OBJECT_ID, DATA), held].concat());
    let version = definite(0x02, &[1]);
    let algorithms = definite(0x31, &definite(SEQUENCE, &definite(OBJECT_ID, &[0x60, 1])));
    let signers = definite(0x31, &[0; 300]);
    let signed = element(SEQUENCE, &[version, algorithms, held, signers].concat());
    element(SEQUENCE, &[definite(OBJECT_ID, SIGNED_DATA), element(TAGGED, &signed)].concat())
}

#[test]
fn the_message_signed_is_read_from_a_signature_that_says_every_length() {
    assert_eq!(signed_message(&signature(definite, &definite(OCTETS, MESSAGE))).as_deref(), Some(MESSAGE));
    let long = MESSAGE.repeat(2_000);
    assert_eq!(signed_message(&signature(definite, &definite(OCTETS, &long))), Some(long));
}

#[test]
fn the_message_signed_is_put_together_from_its_pieces() {
    let (first, second) = MESSAGE.split_at(11);
    let pieces = [definite(OCTETS, first), definite(OCTETS, second)].concat();
    assert_eq!(signed_message(&signature(indefinite, &indefinite(PIECES, &pieces))).as_deref(), Some(MESSAGE));
    assert_eq!(signed_message(&signature(definite, &definite(PIECES, &pieces))).as_deref(), Some(MESSAGE));
}

#[test]
fn a_signature_that_stands_beside_its_message_holds_none() {
    assert_eq!(signed_message(&signature(definite, &[])), None);
    assert_eq!(signed_message(&signature(indefinite, &[])), None);
}

#[test]
fn what_is_encrypted_or_no_signature_is_not_read() {
    /// 1.2.840.113549.1.7.3.
    const ENVELOPED: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x03];
    let encrypted = [definite(OBJECT_ID, ENVELOPED), definite(TAGGED, &definite(SEQUENCE, &[2, 1, 0]))].concat();
    assert_eq!(signed_message(&definite(SEQUENCE, &encrypted)), None);
    assert_eq!(signed_message(b""), None);
    assert_eq!(signed_message(b"-----BEGIN PKCS7-----"), None);
}

/// Every cut, and every byte turned to what a length makes the most of, is read without a panic.
#[test]
fn a_garbled_signature_is_never_read_past_its_end() {
    for signature in [
        signature(definite, &definite(OCTETS, MESSAGE)),
        signature(indefinite, &indefinite(PIECES, &definite(OCTETS, MESSAGE))),
    ] {
        for at in 0..signature.len() {
            signed_message(&signature[..at]);
            for byte in [0x00, 0x7F, 0x80, 0x84, 0xFF] {
                let mut garbled = signature.clone();
                garbled[at] = byte;
                signed_message(&garbled);
            }
        }
    }
    let cut = signature(indefinite, &indefinite(PIECES, &definite(OCTETS, MESSAGE)));
    let end = cut.windows(MESSAGE.len()).position(|bytes| bytes == MESSAGE).unwrap() + MESSAGE.len();
    assert_eq!(signed_message(&cut[..end]), None, "a message cut short isn’t shown as the whole of it");
}

#[test]
fn hostile_signatures_are_read_in_linear_time() {
    let empty = definite(OCTETS, &[]).repeat(500_000);
    assert_eq!(signed_message(&signature(indefinite, &indefinite(PIECES, &empty))), Some(Vec::new()));
    assert_eq!(signed_message(&signature(indefinite, &indefinite(PIECES, &[PIECES, 0x80].repeat(500_000)))), None);
}
