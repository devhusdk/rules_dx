macro_rules! make_main {
    ($value:expr) => {
        fn main() {
            println!("{}", $value);
        }
    };
}

make_main!(item_macro_computed::answer());
