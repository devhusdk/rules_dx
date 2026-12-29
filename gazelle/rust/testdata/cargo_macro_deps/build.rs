macro_rules! compile {
    ($f:expr) => {
        cc::Build::new().file($f).compile("x")
    };
}

fn main() {
    compile!("x.c");
}
