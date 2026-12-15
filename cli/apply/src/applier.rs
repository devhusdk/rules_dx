use alloc::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use dx_digest::sha256_hex;

use super::envelope::Envelope;
use super::validators::{ValidationError, file_key, validate, validate_path};

pub trait FileSystem {
    fn read(&self, path: &Path) -> io::Result<Option<Vec<u8>>>;
    #[inline]
    fn resolve(&self, root: &Path, relative: &str) -> io::Result<PathBuf> {
        Ok(root.join(relative))
    }
    fn write_atomic(&self, path: &Path, content: &[u8]) -> io::Result<()>;
}

#[derive(Debug, Clone, Copy)]
pub struct RealFileSystem;

impl FileSystem for RealFileSystem {
    #[inline]
    fn read(&self, path: &Path) -> io::Result<Option<Vec<u8>>> {
        match fs::read(path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    #[inline]
    fn resolve(&self, root: &Path, relative: &str) -> io::Result<PathBuf> {
        dx_path_resolve::resolve_target_in_workspace(root, relative)
    }

    #[inline]
    fn write_atomic(&self, path: &Path, content: &[u8]) -> io::Result<()> {
        dx_atomic_fs::write_atomic(path, content)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct HookError {
    message: String,
}

impl HookError {
    #[must_use]
    #[inline]
    pub fn message(&self) -> &str {
        &self.message
    }

    #[must_use]
    #[inline]
    pub const fn new(message: String) -> Self {
        Self { message }
    }
}

impl From<String> for HookError {
    #[inline]
    fn from(message: String) -> Self {
        Self { message }
    }
}

pub trait HookRunner {
    fn run(&self, path: &Path) -> Result<(), HookError>;
}

#[derive(Debug, Clone, Copy)]
pub struct NoHooks;

impl HookRunner for NoHooks {
    #[inline]
    fn run(&self, _path: &Path) -> Result<(), HookError> {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedFile {
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyReport {
    pub applied: Vec<AppliedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ApplyError {
    #[error("envelope repeats path: {path}")]
    DuplicatePath { path: String },
    #[error("hook failed for {path}: {message}")]
    Hook { path: String, message: String },
    #[error("I/O failed for {path}: {message}")]
    Io { path: String, message: String },
    #[error(
        "envelope writes {first} and {path}, one file on case-insensitive or Windows filesystems; keep one of them"
    )]
    SameFile { first: String, path: String },
    #[error("validation failed for {path}: {cause}")]
    Validation {
        cause: ValidationError,
        path: String,
    },
}

#[inline]
pub fn apply_envelope(
    envelope: &Envelope,
    workspace_root: &Path,
    fs: &dyn FileSystem,
    hooks: &dyn HookRunner,
) -> Result<ApplyReport, ApplyError> {
    let mut seen = BTreeMap::new();
    let mut checked = Vec::with_capacity(envelope.operations.len());
    for op in &envelope.operations {
        if let Some(first) = seen.insert(file_key(&op.path), op.path.as_str()) {
            return Err(if first == op.path {
                ApplyError::DuplicatePath {
                    path: op.path.clone(),
                }
            } else {
                ApplyError::SameFile {
                    first: first.to_owned(),
                    path: op.path.clone(),
                }
            });
        }
        let invalid = |cause| ApplyError::Validation {
            cause,
            path: op.path.clone(),
        };
        validate_path(&op.path).map_err(invalid)?;
        let io_error = |err: io::Error| ApplyError::Io {
            path: op.path.clone(),
            message: err.to_string(),
        };
        let path = fs.resolve(workspace_root, &op.path).map_err(io_error)?;
        let existing = fs.read(&path).map_err(io_error)?;
        validate(op, existing.as_deref()).map_err(invalid)?;
        checked.push((op, path));
    }
    let mut applied = Vec::with_capacity(checked.len());
    for (op, path) in checked {
        fs.write_atomic(&path, op.content.as_bytes())
            .map_err(|err| ApplyError::Io {
                path: op.path.clone(),
                message: err.to_string(),
            })?;
        hooks.run(&path).map_err(|error| ApplyError::Hook {
            path: op.path.clone(),
            message: error.message().to_owned(),
        })?;
        applied.push(AppliedFile {
            path: op.path.clone(),
            sha256: sha256_hex(op.content.as_bytes()),
        });
    }
    Ok(ApplyReport { applied })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fs::{create_dir_all, read_dir, remove_file};
    use std::sync::{Mutex, MutexGuard};

    use dx_os_sys_core::fs::link_dir;
    use dx_path_resolve::workspace::LEAVES_WORKSPACE;

    use super::super::envelope::{ENVELOPE_VERSION, FileOperation};
    use super::*;

    struct FakeFs {
        files: Mutex<HashMap<PathBuf, Vec<u8>>>,
    }

    impl FakeFs {
        fn files(&self) -> MutexGuard<'_, HashMap<PathBuf, Vec<u8>>> {
            self.files.lock().expect("fake fs lock")
        }

        fn new() -> Self {
            Self {
                files: Mutex::new(HashMap::new()),
            }
        }
    }

    impl FileSystem for FakeFs {
        fn read(&self, path: &Path) -> io::Result<Option<Vec<u8>>> {
            Ok(self.files().get(path).cloned())
        }

        fn resolve(&self, root: &Path, relative: &str) -> io::Result<PathBuf> {
            Ok(root.join(relative))
        }

        fn write_atomic(&self, path: &Path, content: &[u8]) -> io::Result<()> {
            drop(self.files().insert(path.to_owned(), content.to_vec()));
            Ok(())
        }
    }

    struct FailHooks;

    impl HookRunner for FailHooks {
        fn run(&self, _path: &Path) -> Result<(), HookError> {
            Err(HookError::new("hook exploded".to_owned()))
        }
    }

    struct FlakyFs {
        fail_read: bool,
        fail_write: bool,
    }

    impl FileSystem for FlakyFs {
        fn read(&self, _path: &Path) -> io::Result<Option<Vec<u8>>> {
            if self.fail_read {
                Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"))
            } else {
                Ok(None)
            }
        }

        fn resolve(&self, root: &Path, relative: &str) -> io::Result<PathBuf> {
            Ok(root.join(relative))
        }

        fn write_atomic(&self, _path: &Path, _content: &[u8]) -> io::Result<()> {
            if self.fail_write {
                Err(io::Error::new(
                    io::ErrorKind::ReadOnlyFilesystem,
                    "read-only",
                ))
            } else {
                Ok(())
            }
        }
    }

    fn create_envelope() -> Envelope {
        Envelope {
            operations: vec![FileOperation {
                content: "hi\n".to_owned(),
                original_sha256: None,
                path: "new.txt".to_owned(),
            }],
            version: ENVELOPE_VERSION,
        }
    }

    fn root() -> PathBuf {
        PathBuf::from("/ws")
    }

    fn update(content: &str) -> FileOperation {
        FileOperation {
            content: content.to_owned(),
            original_sha256: Some(sha256_hex(b"old\n")),
            path: "a.txt".to_owned(),
        }
    }

    #[test]
    fn applies_update_and_reports_digest() {
        let fs = FakeFs::new();
        drop(fs.files().insert(root().join("a.txt"), b"old\n".to_vec()));
        let envelope = Envelope {
            operations: vec![update("new\n")],
            version: ENVELOPE_VERSION,
        };
        let report = apply_envelope(&envelope, &root(), &fs, &NoHooks).expect("apply");
        assert_eq!(
            report.applied,
            vec![AppliedFile {
                path: "a.txt".to_owned(),
                sha256: sha256_hex(b"new\n"),
            }]
        );
        assert_eq!(
            fs.files().get(&root().join("a.txt")),
            Some(&b"new\n".to_vec())
        );
    }

    #[test]
    fn applies_create() {
        let fs = FakeFs::new();
        let envelope = Envelope {
            operations: vec![FileOperation {
                content: "hi\n".to_owned(),
                original_sha256: None,
                path: "sub/new.txt".to_owned(),
            }],
            version: ENVELOPE_VERSION,
        };
        let report = apply_envelope(&envelope, &root(), &fs, &NoHooks).expect("apply");
        assert_eq!(report.applied.len(), 1);
        assert_eq!(
            fs.files().get(&root().join("sub/new.txt")),
            Some(&b"hi\n".to_vec())
        );
    }

    #[test]
    fn validation_failure_aborts_before_write() {
        let fs = FakeFs::new();
        drop(
            fs.files()
                .insert(root().join("a.txt"), b"changed\n".to_vec()),
        );
        let envelope = Envelope {
            operations: vec![update("new\n")],
            version: ENVELOPE_VERSION,
        };
        let err = apply_envelope(&envelope, &root(), &fs, &NoHooks).expect_err("stale digest");
        assert_eq!(
            err,
            ApplyError::Validation {
                cause: ValidationError::DigestMismatch {
                    path: "a.txt".to_owned()
                },
                path: "a.txt".to_owned(),
            }
        );
        assert_eq!(
            fs.files().get(&root().join("a.txt")),
            Some(&b"changed\n".to_vec())
        );
    }

    #[test]
    fn hook_failure_aborts_with_hook_error() {
        let fs = FakeFs::new();
        drop(fs.files().insert(root().join("a.txt"), b"old\n".to_vec()));
        let envelope = Envelope {
            operations: vec![update("new\n")],
            version: ENVELOPE_VERSION,
        };
        let err = apply_envelope(&envelope, &root(), &fs, &FailHooks).expect_err("hook must fail");
        assert_eq!(
            err,
            ApplyError::Hook {
                path: "a.txt".to_owned(),
                message: "hook exploded".to_owned(),
            }
        );
        assert_eq!(
            HookError::new("hook exploded".to_owned()).to_string(),
            "hook exploded"
        );
        assert_eq!(
            HookError::from("hook exploded".to_owned()).message(),
            "hook exploded"
        );
    }

    #[test]
    fn real_filesystem_reads_writes_and_reports_errors() {
        let scratch = dx_test_scratch::tempdir("dx-apply-fs-");
        let dir = scratch.path().to_path_buf();
        let fs = RealFileSystem;
        let nested = dir.join("sub").join("a.txt");
        assert_eq!(fs.read(&nested).expect("missing reads as none"), None);
        fs.write_atomic(&nested, b"hello\n").expect("write");
        assert_eq!(
            fs.read(&nested).expect("read back"),
            Some(b"hello\n".to_vec())
        );
        let entries: Vec<_> = read_dir(dir.join("sub"))
            .expect("list target dir")
            .map(|entry| {
                entry
                    .expect("dir entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(entries, vec!["a.txt".to_owned()]);
        fs.write_atomic(&nested, b"updated\n").expect("overwrite");
        assert_eq!(
            fs.read(&nested).expect("read overwrite"),
            Some(b"updated\n".to_vec())
        );
        let entries_after: Vec<_> = read_dir(dir.join("sub"))
            .expect("list target dir after overwrite")
            .map(|entry| {
                entry
                    .expect("dir entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(entries_after, vec!["a.txt".to_owned()]);
        let dir_kind = fs.read(&dir).expect_err("directory is not a file").kind();
        assert_ne!(dir_kind, io::ErrorKind::NotFound);
        let bare = PathBuf::from("dx-apply-bare-tmp.txt");
        fs.write_atomic(&bare, b"bare\n").expect("bare write");
        assert_eq!(fs.read(&bare).expect("bare read"), Some(b"bare\n".to_vec()));
        remove_file(&bare).expect("bare cleanup");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn read_failure_maps_to_io_error() {
        let fs = FlakyFs {
            fail_read: true,
            fail_write: false,
        };
        let envelope = Envelope {
            operations: vec![update("new\n")],
            version: ENVELOPE_VERSION,
        };
        assert_eq!(
            apply_envelope(&envelope, &root(), &fs, &NoHooks).expect_err("read must fail"),
            ApplyError::Io {
                path: "a.txt".to_owned(),
                message: "denied".to_owned(),
            }
        );
    }

    #[test]
    fn write_failure_maps_to_io_error() {
        let fs = FlakyFs {
            fail_read: false,
            fail_write: true,
        };
        assert_eq!(
            apply_envelope(&create_envelope(), &root(), &fs, &NoHooks)
                .expect_err("write must fail"),
            ApplyError::Io {
                path: "new.txt".to_owned(),
                message: "read-only".to_owned(),
            }
        );
    }

    #[test]
    fn flaky_success_applies_create() {
        let fs = FlakyFs {
            fail_read: false,
            fail_write: false,
        };
        let report = apply_envelope(&create_envelope(), &root(), &fs, &NoHooks).expect("apply");
        assert_eq!(report.applied.len(), 1);
        assert_eq!(report.applied[0].path, "new.txt");
    }

    #[test]
    fn path_is_validated_before_any_read() {
        let fs = FlakyFs {
            fail_read: true,
            fail_write: false,
        };
        for path in ["../secret.txt", "/etc/shadow"] {
            let envelope = Envelope {
                operations: vec![FileOperation {
                    content: "x\n".to_owned(),
                    original_sha256: None,
                    path: path.to_owned(),
                }],
                version: ENVELOPE_VERSION,
            };
            let err = apply_envelope(&envelope, &root(), &fs, &NoHooks).expect_err("bad path");
            assert!(
                matches!(
                    err,
                    ApplyError::Validation {
                        cause: ValidationError::EscapesWorkspace | ValidationError::AbsolutePath,
                        ..
                    }
                ),
                "path: {path:?}, err: {err:?}"
            );
        }
    }

    #[test]
    fn later_validation_failure_writes_nothing() {
        let fs = FakeFs::new();
        drop(
            fs.files()
                .insert(root().join("a.txt"), b"changed\n".to_vec()),
        );
        let envelope = Envelope {
            operations: vec![
                FileOperation {
                    content: "1\n".to_owned(),
                    original_sha256: None,
                    path: "first.txt".to_owned(),
                },
                update("new\n"),
            ],
            version: ENVELOPE_VERSION,
        };
        drop(apply_envelope(&envelope, &root(), &fs, &NoHooks).expect_err("stale digest"));
        assert_eq!(fs.files().get(&root().join("first.txt")), None);
    }

    #[test]
    fn duplicate_paths_are_rejected() {
        let fs = FakeFs::new();
        let envelope = Envelope {
            operations: vec![
                FileOperation {
                    content: "1\n".to_owned(),
                    original_sha256: None,
                    path: "a.txt".to_owned(),
                },
                FileOperation {
                    content: "2\n".to_owned(),
                    original_sha256: Some(sha256_hex(b"1\n")),
                    path: "a.txt".to_owned(),
                },
            ],
            version: ENVELOPE_VERSION,
        };
        assert_eq!(
            apply_envelope(&envelope, &root(), &fs, &NoHooks).expect_err("duplicate path"),
            ApplyError::DuplicatePath {
                path: "a.txt".to_owned()
            }
        );
        assert_eq!(fs.files().get(&root().join("a.txt")), None);
    }

    #[test]
    fn paths_naming_one_file_on_case_insensitive_or_windows_filesystems_are_rejected() {
        let create = |path: &str| FileOperation {
            content: "x\n".to_owned(),
            original_sha256: None,
            path: path.to_owned(),
        };
        for (first, second) in [
            ("README.md", "readme.md"),
            ("Src/a.txt", "src/A.TXT"),
            ("a.txt", "a.txt."),
            ("dir /a.txt", "dir/a.txt"),
        ] {
            let fs = FakeFs::new();
            let envelope = Envelope {
                operations: vec![create("other.txt"), create(first), create(second)],
                version: ENVELOPE_VERSION,
            };
            assert_eq!(
                apply_envelope(&envelope, &root(), &fs, &NoHooks).expect_err("same file"),
                ApplyError::SameFile {
                    first: first.to_owned(),
                    path: second.to_owned(),
                },
                "{first} and {second}"
            );
            assert!(fs.files().is_empty(), "{first} and {second}");
        }
        let distinct = Envelope {
            operations: vec![create("a.txt"), create("a.txt.bak"), create("b/a.txt")],
            version: ENVELOPE_VERSION,
        };
        let report = apply_envelope(&distinct, &root(), &FakeFs::new(), &NoHooks).expect("apply");
        assert_eq!(report.applied.len(), 3);
    }

    #[test]
    fn real_filesystem_refuses_symlink_escape() {
        let scratch = dx_test_scratch::tempdir("dx-apply-link-");
        let workspace = scratch.path().join("ws");
        let outside = scratch.path().join("outside");
        create_dir_all(&workspace).expect("workspace");
        create_dir_all(&outside).expect("outside");
        link_dir(&outside, &workspace.join("link")).expect("symlink");
        let envelope = Envelope {
            operations: vec![FileOperation {
                content: "x\n".to_owned(),
                original_sha256: None,
                path: "link/a.txt".to_owned(),
            }],
            version: ENVELOPE_VERSION,
        };
        assert_eq!(
            apply_envelope(&envelope, &workspace, &RealFileSystem, &NoHooks)
                .expect_err("symlink escape"),
            ApplyError::Io {
                path: "link/a.txt".to_owned(),
                message: LEAVES_WORKSPACE.to_owned(),
            }
        );
        assert!(!outside.join("a.txt").exists());
        scratch.close().expect("cleanup");
    }
}
