macro_rules! make_items {
    ($value:expr) => {
        pub fn answer() -> u32 {
            $value
        }

        #[cfg(test)]
        mod tests {
            #[test]
            fn answers() {
                assert_eq!(super::answer(), $value);
            }
        }
    };
}

make_items!(42);
