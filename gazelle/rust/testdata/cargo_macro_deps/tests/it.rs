macro_rules! check {
    ($e:expr) => {
        pretty_assertions::assert_eq!($e, 1)
    };
}

#[test]
fn one() {
    check!(1);
}
