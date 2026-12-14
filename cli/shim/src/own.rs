use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use dx_os_sys_core::fs as os_fs;
use dx_path::state;
use dx_tree_digest::digest_table;
use dx_tree_digest::stamp_key::{self, Host};

use crate::head;
use crate::protocol::LaunchError;

const RECORD: &str = "dx";

pub(crate) fn dx(workspace: &Path, startup: &[String]) -> Result<PathBuf, LaunchError> {
    let bin = bin_path(workspace);
    let record = state::launcher_dir(workspace).join(RECORD);
    let host = Host::current();
    let before = key(workspace, startup, &host);
    if before
        .as_deref()
        .is_some_and(|key| is_current(&record, key, &bin))
    {
        return Ok(bin);
    }
    head::build(workspace, startup, "cannot build dx")?;
    if let Some(built) = before
        && key(workspace, startup, &host).is_some_and(|after| after == built)
        && let Some(seen) = stamp(&bin)
    {
        drop(save(&record, &entry(&built, &seen)));
    }
    Ok(bin)
}

fn bin_path(workspace: &Path) -> PathBuf {
    workspace
        .join("bazel-bin/cli/cli")
        .join(dx_path::host::host_filename("dx"))
}

fn key(workspace: &Path, startup: &[String], host: &Host) -> Option<String> {
    let table = digest_table::scan(workspace).ok()?;
    let environment = stamp_key::environment(workspace, startup, host)?;
    let mut bytes = table.encode();
    for part in [environment.as_str(), head::TARGET]
        .into_iter()
        .chain(startup.iter().map(String::as_str))
    {
        bytes.extend_from_slice(part.as_bytes());
        bytes.push(0);
    }
    Some(dx_digest::sha256_hex(&bytes))
}

fn stamp(bin: &Path) -> Option<String> {
    let meta = fs::metadata(bin).ok().filter(fs::Metadata::is_file)?;
    let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!(
        "{} {} {}",
        meta.len(),
        mtime.as_nanos(),
        os_fs::inode(&meta)
    ))
}

fn entry(key: &str, stamp: &str) -> String {
    format!("{key}\n{stamp}\n")
}

fn is_current(record: &Path, key: &str, bin: &Path) -> bool {
    stamp(bin).is_some_and(|stamp| {
        fs::read_to_string(record).is_ok_and(|text| text == entry(key, &stamp))
    })
}

fn save(record: &Path, text: &str) -> io::Result<()> {
    fs::create_dir_all(record.parent().unwrap_or(record))?;
    dx_atomic_fs::write_scratch(record, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> dx_test_scratch::TempDir {
        let dir = dx_test_scratch::tempdir("dx-shim-own-");
        fs::write(
            dir.path().join("MODULE.bazel"),
            "module(name = \"rules_dx\")\n",
        )
        .expect("module");
        fs::write(dir.path().join(".bazelrc"), "build --jobs=1\n").expect("rc");
        dir
    }

    fn host() -> Host {
        Host::new(vec![("HOME".to_owned(), "/home/dx".to_owned())], None)
    }

    #[test]
    fn the_key_follows_sources_rc_files_and_startup_but_not_outputs() {
        let dir = workspace();
        let root = dir.path();
        let startup = vec!["--output_base=/ob".to_owned()];
        let first = key(root, &startup, &host()).expect("key");
        fs::create_dir_all(root.join("bazel-bin/cli/cli")).expect("outputs");
        fs::write(bin_path(root), "dx").expect("bin");
        fs::create_dir_all(state::launcher_dir(root)).expect("state");
        assert_eq!(key(root, &startup, &host()).as_ref(), Some(&first));

        fs::write(root.join("main.rs"), "fn main() {}\n").expect("source");
        let edited = key(root, &startup, &host()).expect("key");
        assert_ne!(edited, first);

        fs::write(root.join(".bazelrc"), "build --jobs=2\n").expect("rc");
        let configured = key(root, &startup, &host()).expect("key");
        assert_ne!(configured, edited);

        let other = key(root, &["--output_base=/other".to_owned()], &host()).expect("key");
        assert_ne!(other, configured);

        let pinned = Host::new(
            vec![
                ("HOME".to_owned(), "/home/dx".to_owned()),
                ("USE_BAZEL_VERSION".to_owned(), "9.0.0".to_owned()),
            ],
            None,
        );
        assert_ne!(key(root, &startup, &pinned).expect("key"), configured);
    }

    #[test]
    fn a_record_matches_only_its_key_and_the_binary_it_saw() {
        let dir = workspace();
        let root = dir.path();
        let bin = bin_path(root);
        let record = state::launcher_dir(root).join(RECORD);
        assert!(!is_current(&record, "k", &bin));
        assert_eq!(stamp(&bin), None);

        fs::create_dir_all(bin.parent().expect("bin dir")).expect("outputs");
        fs::write(&bin, "dx one").expect("bin");
        assert!(!is_current(&record, "k", &bin));
        let seen = stamp(&bin).expect("stamp");
        save(&record, &entry("k", &seen)).expect("save");
        assert!(is_current(&record, "k", &bin));
        assert!(!is_current(&record, "other", &bin));

        fs::write(&bin, "dx rebuilt").expect("rebuilt");
        assert!(!is_current(&record, "k", &bin));
        fs::remove_file(&bin).expect("remove");
        assert!(!is_current(&record, "k", &bin));
    }
}
