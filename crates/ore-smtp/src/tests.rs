use super::{Error, Reply, megabytes};

fn reply(code: u16, text: &str) -> Reply {
    Reply { code, lines: vec![text.to_owned()] }
}

#[test]
fn sizes_read_in_megabytes() {
    assert_eq!(megabytes(2_500_000), "2.5 MB");
    assert_eq!(megabytes(9_960_000), "10 MB");
    assert_eq!(megabytes(25_000_000), "25 MB");
    assert_eq!(megabytes(36_700_160), "37 MB");
    assert_eq!(megabytes(40_000), "0.0 MB");
}

#[test]
fn errors_read_as_sentences() {
    let refused = Error::Refused(reply(554, "5.7.1 Message rejected as spam"));
    assert_eq!(refused.to_string(), "The server said: 554 5.7.1 Message rejected as spam");
    let recipient =
        Error::RecipientRefused { recipient: "ghost@example.com".into(), reply: reply(550, "No such user") };
    assert_eq!(recipient.to_string(), "The server won’t take mail for ghost@example.com: 550 No such user");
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
