//! The order in which what waits goes.

use ore_core::MessageId;

use super::{Ask, Queue, Wanted};

/// A queue in which each of `asks` came to wait, in that order.
fn queue(asks: &[(u64, Wanted)]) -> Queue {
    let mut queue = Queue::default();
    for &(message, wanted) in asks {
        queue.add(Ask { message: MessageId(message), wanted });
    }
    queue
}

/// Everything `queue` gives, in the order it goes.
fn order(mut queue: Queue) -> Vec<(u64, Wanted)> {
    std::iter::from_fn(|| queue.take(|_| true)).map(|ask| (ask.message.0, ask.wanted)).collect()
}

#[test]
fn what_someone_waits_for_goes_before_what_is_read_again_and_that_before_what_is_fetched_ahead() {
    use Wanted::{Again, Ahead, Now, Source};
    let queue = queue(&[(1, Ahead), (2, Again), (3, Now), (4, Source), (5, Ahead), (6, Again), (7, Now), (8, Source)]);
    let expected = [(4, Source), (8, Source), (7, Now), (3, Now), (2, Again), (6, Again), (1, Ahead), (5, Ahead)];
    assert_eq!(order(queue), expected, "of those wanted now the latest first, the rest as they came");
}

#[test]
fn a_message_wanted_twice_waits_once_as_whoever_wants_it_soonest() {
    use Wanted::{Again, Ahead, Now};
    let sooner = queue(&[(1, Ahead), (2, Ahead), (2, Again), (3, Now), (1, Now)]);
    assert_eq!(order(sooner), [(1, Now), (3, Now), (2, Again)]);
    let later = queue(&[(1, Now), (2, Now), (1, Ahead), (1, Again)]);
    assert_eq!(order(later), [(2, Now), (1, Now)]);
}

#[test]
fn a_messages_source_and_the_message_read_are_two_downloads() {
    use Wanted::{Now, Source};
    assert_eq!(order(queue(&[(1, Now), (1, Source), (1, Source)])), [(1, Source), (1, Now)]);
}

#[test]
fn a_message_put_back_goes_first_of_those_wanted_as_it_is() {
    use Wanted::{Ahead, Now};
    let mut queue = queue(&[(1, Ahead), (2, Ahead), (3, Now)]);
    let first = queue.take(|ask| ask.wanted == Ahead).unwrap();
    queue.put_back(first);
    queue.put_back(first);
    assert_eq!(order(queue), [(3, Now), (1, Ahead), (2, Ahead)]);
}

#[test]
fn those_let_go_wait_no_longer() {
    use Wanted::{Again, Ahead, Now};
    let mut queue = queue(&[(1, Ahead), (2, Again), (3, Now)]);
    let let_go = queue.take_all(|ask| !ask.wanted.is_waited_for());
    assert_eq!(let_go.iter().map(|ask| ask.message.0).collect::<Vec<_>>(), [2, 1]);
    assert!(!queue.has(|ask| ask.wanted == Again));
    assert_eq!(order(queue), [(3, Now)]);
}
