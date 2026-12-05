use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process;
use std::thread;

const PREFIX: &str = "dx-scratch-";
const ATTEMPTS: u64 = 64;
const REMOVE_BACKOFF_MS: [u64; 6] = [10, 50, 100, 250, 500, 1000];
const ERROR_SHARING_VIOLATION: i32 = 32;

static NEXT: AtomicU64 = AtomicU64::new(0);

pub(crate) struct Scratch {
    root: PathBuf,
}

impl Scratch {
    pub(crate) fn close(self) -> io::Result<()> {
        let mut outcome = fs::remove_dir_all(&self.root);
        for delay in REMOVE_BACKOFF_MS {
            match outcome {
                Err(ref err) if held(err) => thread::sleep(Duration::from_millis(delay)),
                Ok(()) | Err(_) => return outcome,
            }
            outcome = fs::remove_dir_all(&self.root);
        }
        outcome
    }

    pub(crate) fn create(parent: &Path) -> io::Result<Self> {
        let mut last = io::Error::new(io::ErrorKind::AlreadyExists, "no free scratch name");
        for _ in 0..ATTEMPTS {
            let serial = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = parent.join(format!("{PREFIX}{}-{serial}", process::id()));
            match fs::DirBuilder::new().create(&dir) {
                Ok(()) => {
                    return Ok(Self {
                        root: canonical_root(&dir)?,
                    });
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => last = err,
                Err(err) => return Err(err),
            }
        }
        Err(last)
    }

    pub(crate) fn remove(&self, rel: &str) -> io::Result<()> {
        match fs::remove_file(self.resolve(rel)?) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            Ok(()) | Err(_) => Ok(()),
        }
    }

    pub(crate) fn resolve(&self, rel: &str) -> io::Result<PathBuf> {
        let invalid = |what: &str| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("mirror path {what}: {rel}"),
            )
        };
        if rel.is_empty() {
            return Err(invalid("is empty"));
        }
        if rel.contains('\0') {
            return Err(invalid("contains null byte"));
        }
        if rel.contains('\\') {
            return Err(invalid("contains backslash"));
        }
        let mut absolute = self.root.clone();
        for component in Path::new(rel).components() {
            match component {
                Component::Normal(part) => absolute.push(part),
                Component::CurDir => {}
                Component::ParentDir => {
                    if !absolute.pop() || !absolute.starts_with(&self.root) {
                        return Err(invalid("escapes scratch"));
                    }
                }
                Component::RootDir | Component::Prefix(_) => return Err(invalid("is absolute")),
            }
        }
        if absolute.starts_with(&self.root) {
            Ok(absolute)
        } else {
            Err(invalid("escapes scratch"))
        }
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn write(&self, rel: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        let absolute = self.resolve(rel)?;
        if let Some(parent) = absolute.parent() {
            fs::create_dir_all(parent)?;
        }
        if fs::symlink_metadata(&absolute).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("mirror path escapes scratch via symlink: {rel}"),
            ));
        }
        fs::write(&absolute, bytes)?;
        Ok(absolute)
    }
}

fn held(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::PermissionDenied
        || (cfg!(windows) && err.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
}

#[cfg(windows)]
fn canonical_root(dir: &Path) -> io::Result<PathBuf> {
    let full = dir.canonicalize()?;
    let text = full.to_string_lossy();
    let plain = text.strip_prefix(r"\\?\").unwrap_or(&text);
    let mut chars = plain.chars();
    let drive_rooted = matches!(
        (chars.next(), chars.next(), chars.next()),
        (Some(letter), Some(':'), Some('\\')) if letter.is_ascii_alphabetic()
    );
    if drive_rooted {
        Ok(PathBuf::from(plain))
    } else {
        Ok(PathBuf::from(dir.to_string_lossy().replace('/', "\\")))
    }
}

#[cfg(not(windows))]
fn canonical_root(dir: &Path) -> io::Result<PathBuf> {
    dir.canonicalize()
}
