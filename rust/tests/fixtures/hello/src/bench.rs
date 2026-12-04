//! Prints a bencher-format timing line for the hello fixture.

use core::hint::black_box;
use std::io::{self, Write as _};
use std::time::Instant;

fn main() {
    let start = Instant::now();
    let rounds = 1000;
    let mut sum = 0u64;
    for n in 0..rounds {
        sum = sum.wrapping_add(black_box(n));
    }
    let _kept: u64 = black_box(sum);
    let per_iter = start
        .elapsed()
        .as_nanos()
        .checked_div(u128::from(rounds))
        .unwrap_or_default();
    let _ignored: io::Result<()> = writeln!(
        io::stdout(),
        "test sum_small ... bench: {per_iter} ns/iter (+/- 0)"
    );
}
