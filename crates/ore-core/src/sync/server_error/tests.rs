use super::{ServerError, TurnedDown};

#[test]
fn a_message_put_off_for_a_recipient_waits_alone_and_one_refused_for_good_doesnt() {
    let down = |address: &str, said: &str| TurnedDown { address: address.to_owned(), said: said.to_owned() };
    let grey = down("ann@example.com", "450 4.7.1 Greylisted");
    let put_off = ServerError::RecipientsPutOff(vec![grey.clone()]);
    assert_eq!((put_off.stops_all(), put_off.may_pass()), (false, true));
    assert_eq!(put_off.to_string(), "The server put off mail for ann@example.com: 450 4.7.1 Greylisted");
    let refused = ServerError::RecipientsRefused(vec![down("ghost@example.com", "550 No such user"), grey]);
    assert_eq!((refused.stops_all(), refused.may_pass()), (false, false));
    assert_eq!(
        refused.to_string(),
        "The server won’t take mail for ghost@example.com: 550 No such user; ann@example.com: 450 4.7.1 Greylisted"
    );
    let busy = ServerError::Unavailable("Busy.".to_owned());
    assert_eq!((busy.stops_all(), busy.may_pass()), (true, true));
}
