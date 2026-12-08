use super::*;

#[test]
fn minimized_composers_give_way_only_once_squeezing_them_isnt_enough() {
    assert_eq!(giving_way(2, true, 1168.0), 0, "all fit at their own width");
    assert_eq!(giving_way(4, true, 1168.0), 0, "all fit squeezed");
    assert_eq!(giving_way(7, true, 1168.0), 4, "the expanded one keeps its width beside three");
    assert_eq!(giving_way(7, true, 868.0), 6);
    assert_eq!(giving_way(10, false, 868.0), 5, "none expanded: more room for the minimized");
    assert_eq!(giving_way(3, true, 300.0), 3, "the expanded one alone, in a window too narrow for it");
    assert_eq!(giving_way(0, true, 300.0), 0, "nothing to give way");
}
