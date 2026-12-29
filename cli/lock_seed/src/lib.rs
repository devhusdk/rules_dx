use dx_process::root_lock::ROOT_LOCK;
use flate2::bufread::GzDecoder;
use std::fs::OpenOptions;
use std::io;
use std::path::Path;

const SEED: &[u8] = include_bytes!("../lock_seed.gz");

#[inline]
pub fn write(root: &Path) -> io::Result<()> {
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(ROOT_LOCK))
    {
        Ok(mut lock) => io::copy(&mut GzDecoder::new(SEED), &mut lock).map(drop),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_is_written_and_a_lock_that_is_there_is_kept() {
        let scratch = dx_test_scratch::tempdir("dx-lock-seed-");
        write(scratch.path()).expect("seeded");
        let lock = scratch.path().join(ROOT_LOCK);
        let seeded: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&lock).expect("read")).expect("json");
        assert!(seeded["lockFileVersion"].is_u64(), "{seeded}");
        dx_test_scratch::write(scratch.path(), ROOT_LOCK, "mine").expect("own");
        write(scratch.path()).expect("kept");
        assert_eq!(std::fs::read_to_string(&lock).expect("read"), "mine");
    }
}
