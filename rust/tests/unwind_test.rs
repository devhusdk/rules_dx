use std::cell::Cell;
use std::hint::black_box;
use std::panic::{self, AssertUnwindSafe};

struct Counted<'a>(&'a Cell<u32>);

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

#[inline(never)]
fn descend(depth: u32, drops: &Cell<u32>) -> u32 {
    let _counted = Counted(drops);
    assert!(depth > 0, "reached the bottom");
    black_box(descend(black_box(depth - 1), drops)) + 1
}

#[test]
fn a_panic_unwinds_through_every_frame_and_runs_its_drops() {
    let drops = Cell::new(0);
    let caught = panic::catch_unwind(AssertUnwindSafe(|| descend(8, &drops)));
    let payload = caught.expect_err("descend panics at depth 0");
    assert_eq!(payload.downcast_ref::<&str>(), Some(&"reached the bottom"));
    assert_eq!(drops.get(), 9);
}
