use dx_atomic_fs::{EntryKind, LinkPolicy, Mechanism, classify, materialize_file, write_scratch};
use dx_path::host::Os;
use quality_exec_schema::scratch::Scratch;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

pub const WINDOWS_AMBIENT_KEYS: &[&str] = &["SystemRoot"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MirrorContents {
    Bytes(Vec<u8>),
    Link(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirrorFile {
    pub contents: MirrorContents,
    pub mirror_rel: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StagedContents {
    Bytes,
    Copied,
    Linked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedFile {
    pub contents: StagedContents,
    pub mirror_rel: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildOutput {
    pub code: Option<i32>,
    pub stderr: Vec<u8>,
    pub stdout: Vec<u8>,
}

pub fn materialize(scratch: &Scratch, files: &[MirrorFile]) -> io::Result<Vec<StagedFile>> {
    let root = scratch.root();
    let mut staged = Vec::with_capacity(files.len());
    for file in files {
        let absolute = scratch.resolve(&file.mirror_rel)?;
        let parent = absolute.parent().ok_or_else(|| {
            // LCOV_EXCL_LINE - reason: defensive diverge, issue: 1055
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("scratch path has no parent: {}", absolute.display()),
            )
        })?;
        ensure_no_symlink_prefix(root, parent, &file.mirror_rel)?;
        if classify(&absolute)? == EntryKind::Link {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "mirror path escapes scratch via symlink: {}",
                    file.mirror_rel.display()
                ),
            ));
        }
        std::fs::create_dir_all(parent)?;
        ensure_no_symlink_prefix(root, parent, &file.mirror_rel)?;
        let contents = match file.contents {
            MirrorContents::Bytes(ref bytes) => {
                write_scratch(&absolute, bytes)?;
                StagedContents::Bytes
            }
            MirrorContents::Link(ref source) => {
                match materialize_file(source, &absolute, LinkPolicy::LinkOrCopy)? {
                    Mechanism::Linked => StagedContents::Linked,
                    Mechanism::Copied => StagedContents::Copied,
                }
            }
        };
        staged.push(StagedFile {
            mirror_rel: file.mirror_rel.clone(),
            contents,
        });
    }
    Ok(staged)
}

fn ensure_no_symlink_prefix(root: &Path, path: &Path, rel: &Path) -> io::Result<()> {
    let suffix = path.strip_prefix(root).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("mirror path escapes scratch: {}: {error}", rel.display()),
        )
    })?;
    let mut current = root.to_owned();
    for component in suffix.components() {
        use std::path::Component::{CurDir, Normal, ParentDir, Prefix, RootDir};
        match component {
            Normal(part) => current.push(part),
            CurDir => {}
            ParentDir => {
                let _unused = current.pop();
            }
            RootDir | Prefix(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("mirror path escapes scratch: {}", rel.display()),
                ));
            }
        }
        match classify(&current)? {
            EntryKind::Link => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("mirror path escapes scratch via symlink: {}", rel.display()),
                ));
            }
            EntryKind::Missing | EntryKind::File | EntryKind::Directory => {}
        }
    }
    Ok(())
}

#[must_use]
pub fn hermetic_env(
    scratch: &Path,
    extra: &[(OsString, OsString)],
    ambient: &[(OsString, OsString)],
) -> Vec<(OsString, OsString)> {
    build_env(scratch, extra, ambient, Os::host())
}

fn fold_env_key(key: &OsStr, os: Os) -> OsString {
    if os == Os::Windows {
        OsString::from(key.to_string_lossy().to_ascii_uppercase())
    } else {
        key.to_owned()
    }
}

fn push_env_once(
    out: &mut Vec<(OsString, OsString)>,
    seen: &mut HashSet<OsString>,
    key: OsString,
    value: OsString,
    os: Os,
) {
    if seen.insert(fold_env_key(&key, os)) {
        out.push((key, value));
    }
}

fn build_env(
    scratch: &Path,
    extra: &[(OsString, OsString)],
    ambient: &[(OsString, OsString)],
    os: Os,
) -> Vec<(OsString, OsString)> {
    let scratch = scratch.as_os_str().to_owned();
    let mut out = Vec::with_capacity(5 + extra.len() + 1);
    let mut seen = HashSet::new();
    for (key, value) in [
        (OsString::from("TMPDIR"), scratch.clone()),
        (OsString::from("TEMP"), scratch.clone()),
        (OsString::from("TMP"), scratch),
        (OsString::from("LANG"), OsString::from("C.UTF-8")),
        (OsString::from("TZ"), OsString::from("UTC")),
    ] {
        push_env_once(&mut out, &mut seen, key, value, os);
    }
    for row in extra {
        let key = &row.0;
        let value = &row.1;
        push_env_once(&mut out, &mut seen, key.clone(), value.clone(), os);
    }
    if os == Os::Windows {
        let kept: Vec<OsString> = WINDOWS_AMBIENT_KEYS
            .iter()
            .map(|key| fold_env_key(OsStr::new(key), Os::Windows))
            .collect();
        for row in ambient {
            let key = &row.0;
            let value = &row.1;
            if kept.contains(&fold_env_key(key, Os::Windows)) {
                push_env_once(&mut out, &mut seen, key.clone(), value.clone(), os);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scratch_materializes_and_cleans_up() {
        let parent_tmp = dx_test_scratch::tempdir("dx-materialize-");
        let parent = parent_tmp.path().to_path_buf();
        std::fs::create_dir_all(&parent).expect("materialize parent");
        let source = parent.join("native-taplo.toml");
        std::fs::write(&source, b"config = true\n").expect("closure source");
        let scratch = Scratch::create(&parent).expect("scratch");
        let root = scratch.root().to_owned();
        assert!(root.is_dir());
        #[cfg(unix)]
        let linked_target = source.clone();
        let staged = materialize(
            &scratch,
            &[
                MirrorFile {
                    mirror_rel: PathBuf::from("src/main.rs"),
                    contents: MirrorContents::Bytes(b"fn main() {}\n".to_vec()),
                },
                MirrorFile {
                    mirror_rel: PathBuf::from("taplo.toml"),
                    contents: MirrorContents::Link(source),
                },
            ],
        )
        .expect("materialize");
        assert_eq!(
            std::fs::read(root.join("src/main.rs")).expect("read back"),
            b"fn main() {}\n"
        );
        assert_eq!(
            std::fs::read(root.join("taplo.toml")).expect("closure entry"),
            b"config = true\n"
        );
        let closure = staged
            .iter()
            .find(|file| file.mirror_rel == *"taplo.toml")
            .expect("staged closure entry");
        let linked = std::fs::symlink_metadata(root.join("taplo.toml"))
            .expect("metadata")
            .file_type()
            .is_symlink();
        assert_eq!(
            closure.contents,
            if linked {
                StagedContents::Linked
            } else {
                StagedContents::Copied
            },
            "the reported mechanism matches what the scratch tree holds"
        );
        assert_eq!(
            staged[0],
            StagedFile {
                mirror_rel: PathBuf::from("src/main.rs"),
                contents: StagedContents::Bytes,
            }
        );
        #[cfg(unix)]
        assert_eq!(
            std::fs::read_link(root.join("taplo.toml")).expect("symlink preferred on unix"),
            linked_target,
        );
        drop(scratch);
        assert!(!root.exists(), "scratch is removed on drop");
        parent_tmp.close().expect("materialize cleanup");
    }

    #[test]
    fn materialize_copies_closure_entry_when_link_path_exists() {
        let parent_tmp = dx_test_scratch::tempdir("dx-fallback-");
        let parent = parent_tmp.path().to_path_buf();
        std::fs::create_dir_all(&parent).expect("fallback parent");
        let source = parent.join("native.toml");
        std::fs::write(&source, b"config = true\n").expect("closure source");
        let scratch = Scratch::create(&parent).expect("scratch");
        let dest = scratch.root().join("taplo.toml");
        std::fs::write(&dest, b"stale\n").expect("pre-existing link path");
        let staged = materialize(
            &scratch,
            &[MirrorFile {
                mirror_rel: PathBuf::from("taplo.toml"),
                contents: MirrorContents::Link(source),
            }],
        )
        .expect("fallback copy");
        assert_eq!(
            staged[0].contents,
            StagedContents::Copied,
            "an occupied name cannot become a link, so the fallback copy reports itself"
        );
        assert_eq!(
            std::fs::read(&dest).expect("copied entry"),
            b"config = true\n"
        );
        assert!(
            !std::fs::symlink_metadata(&dest)
                .expect("metadata")
                .file_type()
                .is_symlink(),
            "fallback copies instead of linking"
        );
        scratch.close().expect("close");
        parent_tmp.close().expect("fallback cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn materialize_rejects_symlink_directory_escape() {
        let parent_tmp = dx_test_scratch::tempdir("dx-symlink-dir-");
        let parent = parent_tmp.path().to_path_buf();
        let outside = parent.join("outside");
        std::fs::create_dir_all(&outside).expect("outside dir");
        let scratch = Scratch::create(&parent).expect("scratch");
        let root = scratch.root().to_owned();
        std::os::unix::fs::symlink(&outside, root.join("evil")).expect("plant symlink dir");
        assert_eq!(
            std::fs::read_link(root.join("evil")).expect("symlink planted"),
            outside,
        );
        let err = materialize(
            &scratch,
            &[MirrorFile {
                mirror_rel: PathBuf::from("evil/pwned"),
                contents: MirrorContents::Bytes(b"pwned\n".to_vec()),
            }],
        )
        .expect_err("symlink prefix must fail");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(!outside.join("pwned").exists(), "outside stays clean");
        scratch.close().expect("close");
        parent_tmp.close().expect("cleanup");
    }

    #[test]
    fn materialize_rejects_a_directory_source() {
        let parent_tmp = dx_test_scratch::tempdir("dx-mirror-dir-");
        let parent = parent_tmp.path().to_path_buf();
        let outside = parent.join("outside");
        std::fs::create_dir_all(outside.join("nested")).expect("outside dir");
        let scratch = Scratch::create(&parent).expect("scratch");
        let err = materialize(
            &scratch,
            &[MirrorFile {
                mirror_rel: PathBuf::from("tree"),
                contents: MirrorContents::Link(outside.clone()),
            }],
        )
        .expect_err("mirror entries are immutable files, never trees");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(classify(&outside).expect("outside"), EntryKind::Directory);
        assert!(outside.join("nested").is_dir(), "the tree is untouched");
        scratch.close().expect("close");
        parent_tmp.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn materialize_rejects_symlink_file_overwrite() {
        let parent_tmp = dx_test_scratch::tempdir("dx-symlink-file-");
        let parent = parent_tmp.path().to_path_buf();
        let outside = parent.join("secret");
        std::fs::write(&outside, b"secret\n").expect("outside file");
        let scratch = Scratch::create(&parent).expect("scratch");
        let root = scratch.root().to_owned();
        std::os::unix::fs::symlink(&outside, root.join("link")).expect("plant file symlink");
        let err = materialize(
            &scratch,
            &[MirrorFile {
                mirror_rel: PathBuf::from("link"),
                contents: MirrorContents::Bytes(b"pwned\n".to_vec()),
            }],
        )
        .expect_err("symlink target must fail");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(
            std::fs::read(&outside).expect("outside read"),
            b"secret\n",
            "outside unchanged"
        );
        scratch.close().expect("close");
        parent_tmp.close().expect("cleanup");
    }

    fn pair(key: &str, value: &str) -> (OsString, OsString) {
        (OsString::from(key), OsString::from(value))
    }

    fn value_of(env: &[(OsString, OsString)], key: &str) -> Option<OsString> {
        env.iter().find(|row| row.0 == key).map(|row| row.1.clone())
    }

    fn hostile_ambient() -> Vec<(OsString, OsString)> {
        vec![
            pair("TMPDIR", "/evil-tmpdir"),
            pair("TEMP", "/evil-temp"),
            pair("TMP", "/evil-tmp"),
            pair("PATH", "/evil-bin"),
            pair("HOME", "/evil-home"),
            pair("USERPROFILE", "C:\\evil"),
            pair("APPDATA", "C:\\evil-appdata"),
            pair("LOCALAPPDATA", "C:\\evil-local"),
            pair("PYTHONPATH", "/evil-py"),
            pair("PYTHONHOME", "/evil-home-py"),
            pair("NODE_OPTIONS", "--evil"),
            pair("NODE_PATH", "/evil-node"),
            pair("XDG_CONFIG_HOME", "/evil-xdg"),
            pair("HADOLINT_IGNORE", "DL3008"),
            pair("SystemRoot", "C:\\Windows"),
        ]
    }

    #[test]
    fn hermetic_env_is_deterministic_for_an_empty_ambient() {
        let ambient: Vec<(OsString, OsString)> = Vec::new();
        let env = hermetic_env(
            Path::new("/tmp/dx"),
            &[pair("LD_LIBRARY_PATH", "/lib")],
            &ambient,
        );
        assert_eq!(
            env,
            vec![
                pair("TMPDIR", "/tmp/dx"),
                pair("TEMP", "/tmp/dx"),
                pair("TMP", "/tmp/dx"),
                pair("LANG", "C.UTF-8"),
                pair("TZ", "UTC"),
                pair("LD_LIBRARY_PATH", "/lib"),
            ]
        );
    }

    #[test]
    fn hermetic_env_pins_temp_over_ambient_and_extra() {
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            let env = build_env(
                Path::new("/tmp/dx"),
                &[pair("TMPDIR", "/evil"), pair("Temp", "/evil")],
                &hostile_ambient(),
                os,
            );
            for key in ["TMPDIR", "TEMP", "TMP"] {
                assert_eq!(
                    value_of(&env, key),
                    Some(OsString::from("/tmp/dx")),
                    "{key} stays pinned ({os:?})"
                );
            }
        }
    }

    #[test]
    fn hermetic_env_pins_locale_and_time() {
        let ambient: Vec<(OsString, OsString)> = Vec::new();
        let env = hermetic_env(
            Path::new("/tmp/dx"),
            &[
                pair("LANG", "de_DE.UTF-8"),
                pair("TZ", "Europe/Berlin"),
                pair("LC_ALL", "de_DE.UTF-8"),
            ],
            &ambient,
        );
        assert_eq!(
            env.iter().filter(|row| row.0 == "LANG").count(),
            1,
            "exactly one LANG"
        );
        assert_eq!(
            env.iter().filter(|row| row.0 == "TZ").count(),
            1,
            "exactly one TZ"
        );
        assert!(env.contains(&pair("LANG", "C.UTF-8")));
        assert!(env.contains(&pair("TZ", "UTC")));
        assert!(env.contains(&pair("LC_ALL", "de_DE.UTF-8")));
    }

    #[test]
    fn hermetic_env_never_leaks_user_profile_or_config_discovery() {
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            let env = build_env(Path::new("/tmp/dx"), &[], &hostile_ambient(), os);
            for key in [
                "PATH",
                "HOME",
                "USERPROFILE",
                "APPDATA",
                "LOCALAPPDATA",
                "PYTHONPATH",
                "PYTHONHOME",
                "NODE_OPTIONS",
                "NODE_PATH",
                "XDG_CONFIG_HOME",
                "HADOLINT_IGNORE",
            ] {
                assert!(
                    env.iter()
                        .all(|row| fold_env_key(&row.0, os) != fold_env_key(OsStr::new(key), os)),
                    "{key} never leaks ({os:?})"
                );
            }
        }
    }

    #[test]
    fn hermetic_env_inherits_only_system_root_on_windows() {
        let unix = build_env(Path::new("/tmp/dx"), &[], &hostile_ambient(), Os::Linux);
        assert!(
            unix.iter().all(|row| &row.0 != "SystemRoot"),
            "unix inherits nothing"
        );
        let windows = build_env(Path::new("/tmp/dx"), &[], &hostile_ambient(), Os::Windows);
        assert_eq!(
            value_of(&windows, "SystemRoot"),
            Some(OsString::from("C:\\Windows"))
        );
        assert_eq!(
            windows
                .iter()
                .filter(|row| fold_env_key(&row.0, Os::Windows) == "SYSTEMROOT")
                .count(),
            1,
            "exactly one system root"
        );
    }

    #[test]
    fn hermetic_env_prefers_explicit_extra_over_inherited_system_root() {
        let env = build_env(
            Path::new("/tmp/dx"),
            &[pair("SystemRoot", "D:\\alternate")],
            &hostile_ambient(),
            Os::Windows,
        );
        assert_eq!(
            value_of(&env, "SystemRoot"),
            Some(OsString::from("D:\\alternate"))
        );
    }

    #[test]
    fn hermetic_env_collapses_conflicting_casing_deterministically() {
        let env = build_env(
            Path::new("/tmp/dx"),
            &[pair("Path", "/first"), pair("PATH", "/second")],
            &[pair("SystemRoot", "C:\\one"), pair("SYSTEMROOT", "C:\\two")],
            Os::Windows,
        );
        assert_eq!(value_of(&env, "Path"), Some(OsString::from("/first")));
        assert_eq!(
            env.iter()
                .filter(|row| fold_env_key(&row.0, Os::Windows) == "PATH")
                .count(),
            1,
            "one PATH folding"
        );
        assert_eq!(
            value_of(&env, "SystemRoot"),
            Some(OsString::from("C:\\one"))
        );
    }
}
