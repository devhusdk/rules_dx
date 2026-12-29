pub mod macros {
    #[macro_export]
    macro_rules! note {
        ($m:expr) => {
            ::tracing::info!($m)
        };
    }
}

mod checks {
    #![cfg(test)]
    use proptest::prelude::*;

    #[test]
    fn holds() {}
}
