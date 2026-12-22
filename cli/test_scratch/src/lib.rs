use core::ops::{Deref, DerefMut};
use core::time::Duration;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{self, Component, Path, PathBuf};
use std::process::Child;
use std::time::SystemTime;

pub use tempfile::TempDir;

const PREFIX_KEEP: usize = 24;

#[derive(Clone, Copy, Debug)]
pub struct FailingWriter(pub ErrorKind);

impl Write for FailingWriter {
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        Err(self.0.into())
    }

    #[inline]
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(self.0.into())
    }
}

#[derive(Debug)]
pub struct KillOnDrop(Child);

impl KillOnDrop {
    #[must_use]
    #[inline]
    pub const fn new(child: Child) -> Self {
        Self(child)
    }

    #[inline]
    pub fn stop(&mut self) -> io::Result<()> {
        self.0.kill()?;
        self.0.wait().map(|_status| ())
    }
}

impl Deref for KillOnDrop {
    type Target = Child;

    #[inline]
    fn deref(&self) -> &Child {
        &self.0
    }
}

impl DerefMut for KillOnDrop {
    #[inline]
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}

impl Drop for KillOnDrop {
    #[inline]
    fn drop(&mut self) {
        drop(self.stop());
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

fn bounded_prefix(prefix: &str) -> String {
    let sanitized: String = prefix
        .chars()
        .map(|char| {
            if char.is_ascii_alphanumeric() || char == '-' || char == '_' {
                char
            } else {
                '-'
            }
        })
        .collect();
    if sanitized.len() <= PREFIX_KEEP {
        return sanitized;
    }
    let kept: String = sanitized.chars().take(PREFIX_KEEP).collect();
    format!("{kept}-{:x}", fnv1a(prefix.as_bytes()))
}

fn scratch_base(lookup: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    lookup("TEST_TMPDIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(env::temp_dir, PathBuf::from)
}

#[inline]
pub fn scratch(prefix: &str) -> Result<TempDir, String> {
    scratch_in(&scratch_base(|name| env::var_os(name)), prefix)
}

fn scratch_in(base: &Path, prefix: &str) -> Result<TempDir, String> {
    fs::create_dir_all(base)
        .map_err(|err| format!("test scratch creates {}: {err}", base.display()))?;
    let absolute = path::absolute(base)
        .map_err(|err| format!("test scratch resolves {}: {err}", base.display()))?;
    tempfile::Builder::new()
        .prefix(&bounded_prefix(prefix))
        .tempdir_in(&absolute)
        .map_err(|err| {
            format!(
                "test scratch creates {prefix:?} in {}: {err}",
                absolute.display()
            )
        })
}

#[inline]
pub fn write(root: &Path, rel: &str, text: &str) -> Result<(), String> {
    let stays_inside = Path::new(rel)
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    if !stays_inside {
        return Err(format!(
            "test scratch refuses {rel:?}: it leaves {}",
            root.display()
        ));
    }
    let full = root.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("test scratch creates {}: {err}", parent.display()))?;
    }
    fs::write(&full, text).map_err(|err| format!("test scratch writes {}: {err}", full.display()))
}

#[track_caller]
#[inline]
pub fn write_file(root: &Path, rel: &str, text: &str) {
    write(root, rel, text).unwrap_or_else(|err| panic!("{err}"));
}

#[must_use]
#[track_caller]
#[inline]
pub fn tempdir(prefix: &str) -> TempDir {
    scratch(prefix).unwrap_or_else(|err| panic!("{err}"))
}

#[must_use]
#[inline]
pub const fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

#[must_use]
#[track_caller]
#[inline]
pub fn read_file(root: &Path, rel: &str) -> String {
    let full = root.join(rel);
    fs::read_to_string(&full)
        .unwrap_or_else(|err| panic!("test scratch reads {}: {err}", full.display()))
}

#[inline]
pub fn set_modified(path: &Path, at: SystemTime) -> Result<(), String> {
    let mut open = fs::File::options();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let _unused = open
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    #[cfg(not(windows))]
    let _unused = open.read(true);
    open.open(path)
        .and_then(|file| file.set_modified(at))
        .map_err(|err| format!("test scratch ages {}: {err}", path.display()))
}

#[inline]
pub fn write_settled(root: &Path, rel: &str, text: &str) -> Result<(), String> {
    write(root, rel, text)?;
    let past = SystemTime::now()
        .checked_sub(Duration::from_hours(1))
        .ok_or("test scratch has no time an hour ago")?;
    set_modified(&root.join(rel), past)
}

#[inline]
pub fn settle_tree(root: &Path) -> Result<(), String> {
    let past = SystemTime::now()
        .checked_sub(Duration::from_hours(1))
        .ok_or("test scratch has no time an hour ago")?;
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let entries = fs::read_dir(&dir)
            .map_err(|err| format!("test scratch lists {}: {err}", dir.display()))?;
        for entry in entries {
            let path = entry
                .map_err(|err| format!("test scratch lists {}: {err}", dir.display()))?
                .path();
            let kind = fs::symlink_metadata(&path)
                .map_err(|err| format!("test scratch reads {}: {err}", path.display()))?
                .file_type();
            if kind.is_dir() {
                dirs.push(path);
            } else if kind.is_file() {
                set_modified(&path, past)?;
            }
        }
    }
    Ok(())
}

#[must_use]
#[track_caller]
#[inline]
pub fn write_at(root: &Path, rel: &str, text: &str) -> PathBuf {
    write_file(root, rel, text);
    root.join(rel)
}

#[must_use]
#[inline]
pub fn non_utf8_name(prefix: &str, suffix: &str) -> OsString {
    #[cfg(unix)]
    let name = {
        use std::os::unix::ffi::OsStringExt as _;
        OsString::from_vec([prefix.as_bytes(), b"\xff", suffix.as_bytes()].concat())
    };
    #[cfg(windows)]
    let name = {
        use std::os::windows::ffi::OsStringExt as _;
        let units: Vec<u16> = prefix
            .encode_utf16()
            .chain([0xd800])
            .chain(suffix.encode_utf16())
            .collect();
        OsString::from_wide(&units)
    };
    name
}

const EILSEQ: i32 = if cfg!(target_vendor = "apple") {
    92
} else {
    84
};

fn refuses_non_utf8(error: &io::Error) -> bool {
    error.kind() == ErrorKind::PermissionDenied
        || cfg!(unix) && error.raw_os_error() == Some(EILSEQ)
}

#[inline]
pub fn create_non_utf8(
    dir: &Path,
    prefix: &str,
    suffix: &str,
    create: impl Fn(&Path) -> io::Result<()>,
) -> io::Result<PathBuf> {
    let path = dir.join(non_utf8_name(prefix, suffix));
    match create(&path) {
        Err(error) if refuses_non_utf8(&error) => {
            let lossy = dir.join(format!("{prefix}\u{fffd}{suffix}"));
            create(&lossy).map(|()| lossy)
        }
        created => created.map(|()| path),
    }
}

#[inline]
pub fn remove_directory_link(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    let removed = fs::remove_dir(path);
    #[cfg(not(windows))]
    let removed = fs::remove_file(path);
    removed
}

#[inline]
pub fn obey_permissions() {
    #[cfg(target_os = "linux")]
    drop_permission_overrides()
        .unwrap_or_else(|error| panic!("cannot give up root's file access: {error}"));
    #[cfg(all(unix, not(target_os = "linux")))]
    assert!(
        !rustix::process::geteuid().is_root(),
        "root passes every permission check; run this test as a normal user"
    );
}

#[cfg(target_os = "linux")]
fn drop_permission_overrides() -> io::Result<()> {
    use rustix::thread::{
        CapabilitySet, CapabilitySets, capabilities, remove_capability_from_bounding_set,
        set_capabilities,
    };
    let overrides = [CapabilitySet::DAC_OVERRIDE, CapabilitySet::DAC_READ_SEARCH];
    let mut sets: CapabilitySets = capabilities(None)?;
    for capability in overrides {
        if sets.permitted.contains(capability) {
            remove_capability_from_bounding_set(capability)?;
        }
        sets.effective.remove(capability);
        sets.inheritable.remove(capability);
        sets.permitted.remove(capability);
    }
    set_capabilities(None, sets)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use dx_process_core::capture::{DEFAULT_TIMEOUT, run_captured};
    #[cfg(unix)]
    use std::fs::Permissions;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt as _;
    #[cfg(unix)]
    use std::process::Command;

    fn directory_link(target: &Path, link: &Path) -> io::Result<()> {
        dx_os_sys::fs::link_dir(target, link)
    }

    #[test]
    fn long_prefixes_stay_inside_the_windows_path_limit() {
        let long = "dx-exec-test-audit-live-exec__audit__audit_live__audit_live_license_names_uncovered_dependency_sets-license-__go_tests_fixtures_hello:hello-5-ws-";
        let bounded = bounded_prefix(long);
        assert!(bounded.len() <= PREFIX_KEEP + 1 + 16, "{}", bounded.len());
        assert!(bounded.starts_with("dx-exec-test-audit-l"), "{bounded}");
        assert_eq!(bounded, bounded_prefix(long), "stable");
        assert_ne!(bounded, bounded_prefix(&format!("{long}x")), "distinct");
        assert_eq!(
            bounded_prefix("dx-clean-walk-"),
            "dx-clean-walk-",
            "short prefixes pass through"
        );
        assert!(
            !bounded.contains(':'),
            "separators are sanitized: {bounded}"
        );
    }

    #[test]
    fn settle_tree_ages_every_file_but_not_what_a_link_points_at() {
        let dir = scratch("dx-test-scratch-settle-").unwrap();
        let outside = scratch("dx-test-scratch-settle-out-").unwrap();
        write_file(dir.path(), "a/b/c.txt", "c");
        write_file(dir.path(), "top.txt", "t");
        write_file(outside.path(), "kept.txt", "k");
        directory_link(outside.path(), &dir.path().join("linked")).unwrap();
        settle_tree(dir.path()).unwrap();
        let age = |path: &Path| {
            SystemTime::now()
                .duration_since(fs::metadata(path).unwrap().modified().unwrap())
                .unwrap()
        };
        assert!(age(&dir.path().join("a/b/c.txt")) >= Duration::from_mins(50));
        assert!(age(&dir.path().join("top.txt")) >= Duration::from_mins(50));
        assert!(age(&outside.path().join("kept.txt")) < Duration::from_mins(50));
    }

    #[test]
    fn write_file_and_read_file_round_trip_nested_paths() {
        let dir = scratch("dx-test-scratch-write-file-").unwrap();
        write_file(dir.path(), "a/b/c.txt", "hello");
        assert_eq!(read_file(dir.path(), "a/b/c.txt"), "hello");
    }

    #[test]
    #[should_panic(expected = "test scratch reads")]
    fn read_file_panics_naming_the_missing_path() {
        let dir = scratch("dx-test-scratch-read-file-").unwrap();
        let _text = read_file(dir.path(), "missing.txt");
    }

    #[test]
    #[should_panic(expected = "leaves")]
    fn write_file_panics_when_the_path_leaves_the_root() {
        let dir = scratch("dx-test-scratch-write-file-").unwrap();
        write_file(dir.path(), "../escape.txt", "x");
    }

    #[test]
    fn write_creates_nested_parents() {
        let dir = scratch("dx-test-scratch-write-").unwrap();
        write(dir.path(), "a/b/c.txt", "hello").unwrap();
        let text = fs::read_to_string(dir.path().join("a/b/c.txt")).expect("read back");
        assert_eq!(text, "hello");
    }

    #[test]
    fn write_overwrites_existing_file() {
        let dir = scratch("dx-test-scratch-write-").unwrap();
        write(dir.path(), "file.txt", "first").unwrap();
        write(dir.path(), "file.txt", "second").unwrap();
        let text = fs::read_to_string(dir.path().join("file.txt")).expect("read back");
        assert_eq!(text, "second");
    }

    #[test]
    fn scratch_uses_prefix_and_exists() {
        let dir = scratch("dx-test-scratch-").unwrap();
        assert!(dir.path().is_dir(), "scratch exists: {:?}", dir.path());
        let name = dir.path().file_name().expect("tempdir has a name");
        assert!(
            name.to_string_lossy().starts_with("dx-test-scratch-"),
            "prefix honored: {name:?}"
        );
    }

    #[test]
    fn scratch_base_prefers_test_tmpdir() {
        let set = scratch_base(|_| Some("/bazel/test_tmp".into()));
        assert_eq!(set, PathBuf::from("/bazel/test_tmp"));
        assert_eq!(scratch_base(|_| Some("".into())), env::temp_dir());
        assert_eq!(scratch_base(|_| None), env::temp_dir());
    }

    #[test]
    fn scratch_lives_under_test_tmpdir_under_bazel() {
        let base = env::var_os("TEST_TMPDIR")
            .filter(|dir| !dir.is_empty())
            .expect("bazel test sets TEST_TMPDIR");
        let dir = scratch("dx-test-scratch-base-").unwrap();
        assert!(
            dir.path().starts_with(&base),
            "{:?} under {base:?}",
            dir.path()
        );
    }

    #[test]
    fn scratches_are_unique() {
        let first = scratch("dx-test-scratch-").unwrap();
        let second = scratch("dx-test-scratch-").unwrap();
        assert_ne!(first.path(), second.path(), "unique dirs");
    }

    #[test]
    fn scratch_cleans_on_drop() {
        let path = {
            let dir = scratch("dx-test-scratch-").unwrap();
            let path = dir.path().to_path_buf();
            assert!(path.is_dir(), "exists before drop");
            path
        };
        assert!(!path.exists(), "removed on drop: {path:?}");
    }

    #[test]
    fn remove_directory_link_keeps_the_target() {
        let dir = scratch("dx-test-scratch-link-").unwrap();
        let target = dir.path().join("target");
        fs::create_dir_all(&target).expect("target");
        fs::write(target.join("marker"), "marker").expect("marker");
        let link = dir.path().join("link");
        directory_link(&target, &link).expect("directory link");
        remove_directory_link(&link).expect("remove directory link");
        assert!(fs::symlink_metadata(&link).is_err(), "link removed");
        assert_eq!(
            fs::read_to_string(target.join("marker")).expect("marker survives"),
            "marker",
            "the target is not followed"
        );
    }

    #[cfg(unix)]
    #[test]
    fn obeyed_permissions_bind_the_thread_and_its_children() {
        let dir = scratch("dx-test-scratch-obey-").unwrap();
        let locked = dir.path().join("locked");
        fs::create_dir_all(&locked).unwrap();
        fs::set_permissions(&locked, Permissions::from_mode(0o555u32)).unwrap();
        obey_permissions();
        let own = fs::write(locked.join("own"), "x").unwrap_err();
        let mut probe = Command::new(env::var_os("DX_PROCESS_PROBE").unwrap());
        let _command = probe.arg(format!("--started={}", locked.join("child").display()));
        let child = run_captured(&mut probe, DEFAULT_TIMEOUT).unwrap();
        assert_eq!(own.kind(), ErrorKind::PermissionDenied);
        assert_ne!(child.code, Some(0i32), "{child:?}");
        assert_eq!(fs::read_dir(&locked).unwrap().count(), 0);
        obey_permissions();
    }

    #[test]
    fn write_refuses_paths_that_leave_the_root() {
        let dir = scratch("dx-test-scratch-escape-").unwrap();
        let root = dir.path().join("root");
        fs::create_dir_all(&root).unwrap();
        let outside = dir.path().join("outside.txt");
        let absolute = outside.to_string_lossy().into_owned();
        for rel in [
            absolute.as_str(),
            "../outside.txt",
            "a/../../outside.txt",
            "C:\\x\\y",
        ] {
            let result = write(&root, rel, "x");
            if cfg!(windows) || rel != "C:\\x\\y" {
                let err = result.expect_err("path must be refused");
                assert!(err.contains("refuses"), "{rel}: {err}");
            }
        }
        assert!(!outside.exists(), "nothing written outside the root");
    }

    #[test]
    fn scratch_creates_a_missing_base_and_returns_absolute_paths() {
        let dir = scratch("dx-test-scratch-base-").unwrap();
        let missing = dir.path().join("not/yet");
        let made = scratch_in(&missing, "dx-x-").unwrap();
        assert!(made.path().is_dir());
        assert!(made.path().is_absolute());
        let relative = scratch_in(Path::new("."), "dx-rel-").unwrap();
        assert!(relative.path().is_absolute(), "{:?}", relative.path());
    }

    #[test]
    fn non_utf8_names_keep_their_prefix_and_suffix() {
        let name = non_utf8_name("in-", ".xml");
        assert_eq!(name.to_str(), None);
        assert_eq!(name.to_string_lossy(), "in-\u{fffd}.xml");
    }

    #[test]
    fn create_non_utf8_makes_the_name_or_its_lossy_form() {
        let dir = scratch("dx-test-scratch-odd-").unwrap();
        let made = create_non_utf8(dir.path(), "a", ".txt", |path| fs::write(path, "x")).unwrap();
        assert_eq!(made.parent(), Some(dir.path()));
        assert_eq!(made.file_name().unwrap().to_string_lossy(), "a\u{fffd}.txt");
        assert_eq!(fs::read_to_string(&made).unwrap(), "x");
    }

    #[test]
    fn a_refused_non_utf8_name_falls_back_to_its_lossy_form() {
        let dir = scratch("dx-test-scratch-refused-").unwrap();
        let refusing = |path: &Path| {
            if path.to_str().is_some() {
                fs::create_dir_all(path)
            } else {
                Err(ErrorKind::PermissionDenied.into())
            }
        };
        let made = create_non_utf8(dir.path(), "b", "", refusing).unwrap();
        assert_eq!(made, dir.path().join("b\u{fffd}"));
        assert!(made.is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn dropping_the_guard_kills_and_reaps_the_child() {
        let child = KillOnDrop::new(
            std::process::Command::new(env::var_os("DX_PROCESS_PROBE").unwrap())
                .arg("--hold")
                .spawn()
                .unwrap(),
        );
        let pid = child.id();
        drop(child);
        assert!(dx_os_sys::exit::wait_gone(pid, Duration::ZERO).unwrap());
    }

    #[test]
    fn other_create_errors_are_returned() {
        let dir = scratch("dx-test-scratch-missing-").unwrap();
        let missing = dir.path().join("missing");
        let error = create_non_utf8(&missing, "c", "", |path| fs::write(path, "x")).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::NotFound);
    }
}
