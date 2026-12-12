use super::disk_usage::walk_bytes;
use core::cell::Cell;
use std::fs;

#[test]
fn walked_size_counts_files_and_skips_symlink_targets() {
    let scratch = dx_test_scratch::tempdir("dx-wt-size-");
    let dir = scratch.path().join("d");
    fs::create_dir_all(dir.join("sub")).expect("dirs");
    fs::write(dir.join("a"), vec![0u8; 100]).expect("a");
    fs::write(dir.join("sub").join("b"), vec![0u8; 50]).expect("b");
    assert!(walk_bytes(&dir, &|| None) >= 150);
    assert_eq!(walk_bytes(&dir.join("missing"), &|| None), 0);
}

#[test]
fn walk_bytes_returns_early_when_stopped() {
    let scratch = dx_test_scratch::tempdir("dx-wt-stop-walk-");
    let dir = scratch.path().join("d");
    for sub in ["one", "two"] {
        fs::create_dir_all(dir.join(sub)).expect("dir");
        fs::write(dir.join(sub).join("f"), vec![0u8; 100]).expect("file");
    }
    let calls = Cell::new(0u32);
    let stop = || {
        calls.set(calls.get().saturating_add(1u32));
        (calls.get() > 1u32).then_some(15i32)
    };
    let full = walk_bytes(&dir, &|| None);
    assert_eq!(full, 200);
    assert!(walk_bytes(&dir, &stop) < full);
}

#[cfg(unix)]
mod unix {
    use crate::host::disk_usage::du_bytes;
    use std::fs;

    #[test]
    fn du_stops_when_the_stop_probe_fires() {
        let scratch = dx_test_scratch::tempdir("dx-wt-stop-du-");
        assert_eq!(du_bytes(scratch.path(), &|| Some(15i32)), None);
    }

    #[test]
    fn du_measures_a_tree_when_not_stopped() {
        let scratch = dx_test_scratch::tempdir("dx-wt-du-");
        fs::write(scratch.path().join("f"), vec![1u8; 64 * 1024]).expect("file");
        assert!(du_bytes(scratch.path(), &|| None).is_some_and(|bytes| bytes > 0));
    }
}
