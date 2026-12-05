//! Criterion benchmark for the fixture parser.
use core::hint::black_box;
use core::time::Duration;

use criterion::{criterion_group, criterion_main, Criterion};

fn parse(input: &str) -> u32 {
    input
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|byte| u32::from(byte.saturating_sub(b'0')))
        .sum()
}

fn parse_small(criterion: &mut Criterion) {
    let _benched = criterion.bench_function("parse_small", |bencher| {
        bencher.iter(|| parse(black_box("a1b2c3d4")));
    });
}

criterion_group! {
    name = benches;
    config = Criterion::default()
        .sample_size(10)
        .warm_up_time(Duration::from_millis(100))
        .measurement_time(Duration::from_millis(300));
    targets = parse_small
}
criterion_main!(benches);
