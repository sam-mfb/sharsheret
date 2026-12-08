use clock_testing::FixedClock;

#[test]
fn the_next_run_is_the_next_multiple_of_the_interval() {
    assert_eq!(schedule::next_run(&FixedClock(125), 60), 180);
}
