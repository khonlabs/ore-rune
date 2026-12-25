use super::{Error, RefusedRecipient, Reply};

fn reply(code: u16, text: &str) -> Reply {
    Reply { code, lines: vec![text.to_owned()] }
}

#[test]
fn errors_read_as_sentences() {
    let refused = Error::Refused(reply(554, "5.7.1 Message rejected as spam"));
    assert_eq!(refused.to_string(), "The server said: 554 5.7.1 Message rejected as spam");
    let recipient = |address: &str, reply| RefusedRecipient { address: address.into(), reply };
    let ghost = recipient("ghost@example.com", reply(550, "No such user"));
    let one = Error::RecipientsRefused(vec![ghost.clone()]);
    assert_eq!(one.to_string(), "The server won’t take mail for ghost@example.com: 550 No such user");
    let two = Error::RecipientsRefused(vec![ghost, recipient("full@example.com", reply(452, "Mailbox full"))]);
    assert_eq!(
        two.to_string(),
        "The server won’t take mail for ghost@example.com: 550 No such user; full@example.com: 452 Mailbox full"
    );
    let large = Error::TooLarge { size: 31_200_000, limit: 25_000_000 };
    assert_eq!(large.to_string(), "The message is 31 MB, more than the 25 MB the server takes.");
    let uncertain = Error::Uncertain("The server took too long to answer.".into());
    assert_eq!(
        uncertain.to_string(),
        "The message reached the server, but its answer never came, so it may have gone. \
         The server took too long to answer."
    );
    assert_eq!(Error::Garbled("Looked.".into()).to_string(), "The server’s answer didn’t make sense. Looked.");
}
