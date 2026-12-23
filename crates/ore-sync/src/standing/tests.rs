use super::*;

const fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

#[test]
fn copies_of_ore_turned_down_together_ask_again_apart() {
    let now = Duration::from_millis(3_250);
    assert_eq!(hold(1, None, now), Duration::from_millis(1_250));
    assert_eq!(hold(3, None, now), Duration::from_millis(4_250));
    assert_eq!(hold(3, Some(secs(9)), now), Duration::from_millis(9_250));
}

#[test]
fn an_api_that_says_how_long_is_left_alone_as_long() {
    let held = Standing::Clear.throttled(secs(0), Some(secs(10)), secs(1));
    assert_eq!(held.holds(secs(1)), Some(secs(10)));
    assert_eq!(held.holds(secs(9)), Some(secs(2)));
    assert_eq!(held.holds(secs(11)), None);
    let again = held.throttled(secs(11), None, secs(12));
    assert_eq!(again.holds(secs(12)), Some(secs(2)), "the second in a row");
}
