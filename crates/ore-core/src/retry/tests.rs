use jiff::SignedDuration;

use super::wait_after;

#[test]
fn each_failed_try_doubles_the_wait_up_to_an_hour() {
    let waits: Vec<SignedDuration> = [0, 1, 2, 3, 8, 9, 40].into_iter().map(wait_after).collect();
    assert_eq!(
        waits,
        [15, 15, 30, 60, 1920, 3600, 3600].map(SignedDuration::from_secs),
        "no try yet waits as one does"
    );
}
