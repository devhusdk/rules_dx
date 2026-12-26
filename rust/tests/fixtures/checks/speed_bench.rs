use core::hint::black_box;

fn main() {
    let _greeting: String = black_box(checks_library::greet(black_box("world")));
}
