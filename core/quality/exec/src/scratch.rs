use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;
use dx_tool_sys::fs::{make_writable, remove_tree};
use std::env;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process;
use std::thread;

const PREFIX: &str = "dx-scratch-";
pub const SHORT_PREFIX: &str = "dxtmp-";
const ATTEMPTS: u64 = 64;
const REMOVE_BACKOFF_MS: [u64; 6] = [10, 50, 100, 250, 500, 1000];
const ERROR_SHARING_VIOLATION: i32 = 32;

static NEXT: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub struct ShortTmp(PathBuf);

#[derive(Debug)]
pub struct Scratch {
    root: PathBuf,
}

impl Scratch {
    #[inline]
    pub fn close(self) -> io::Result<()> {
        let mut outcome = fs::remove_dir_all(&self.root);
        for delay in REMOVE_BACKOFF_MS {
            match outcome {
                Err(ref err) if held(err) => {}
                Ok(()) | Err(_) => return outcome,
            }
            make_writable(&self.root);
            outcome = fs::remove_dir_all(&self.root);
            if outcome.is_ok() {
                return outcome;
            }
            thread::sleep(Duration::from_millis(delay));
        }
        outcome
    }

    #[inline]
    pub fn copy(&self, rel: &str, from: &Path) -> io::Result<PathBuf> {
        let mut source = fs::File::open(from)?;
        let absolute = self.place(rel)?;
        let _bytes = io::copy(&mut source, &mut fs::File::create(&absolute)?)?;
        Ok(absolute)
    }

    #[inline]
    pub fn create(parent: &Path) -> io::Result<Self> {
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

    fn place(&self, rel: &str) -> io::Result<PathBuf> {
        let absolute = self.resolve(Path::new(rel))?;
        self.refuse_links(&absolute, rel)?;
        if let Some(parent) = absolute.parent() {
            fs::create_dir_all(parent)?;
        }
        Ok(absolute)
    }

    fn refuse_links(&self, path: &Path, rel: &str) -> io::Result<()> {
        let linked = path
            .ancestors()
            .take_while(|dir| *dir != self.root)
            .any(|dir| fs::symlink_metadata(dir).is_ok_and(|meta| meta.file_type().is_symlink()));
        if linked {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("mirror path escapes scratch via symlink: {rel}"),
            ));
        }
        Ok(())
    }

    #[inline]
    pub fn remove(&self, rel: &str) -> io::Result<()> {
        let absolute = self.resolve(Path::new(rel))?;
        if let Some(parent) = absolute.parent() {
            self.refuse_links(parent, rel)?;
        }
        match fs::remove_file(absolute) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            Ok(()) | Err(_) => Ok(()),
        }
    }

    #[inline]
    pub fn resolve(&self, rel: &Path) -> io::Result<PathBuf> {
        let invalid = |what: &str| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("mirror path {what}: {}", rel.display()),
            )
        };
        let raw = rel.as_os_str().as_encoded_bytes();
        if raw.is_empty() {
            return Err(invalid("is empty"));
        }
        if raw.contains(&0) {
            return Err(invalid("contains null byte"));
        }
        if raw.contains(&b'\\') {
            return Err(invalid("contains backslash"));
        }
        let mut absolute = self.root.clone();
        for component in rel.components() {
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

    #[inline]
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    #[inline]
    pub fn write(&self, rel: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        let absolute = self.place(rel)?;
        fs::write(&absolute, bytes)?;
        Ok(absolute)
    }
}

impl Drop for Scratch {
    #[inline]
    fn drop(&mut self) {
        drop(remove_tree(&self.root));
    }
}

impl ShortTmp {
    #[inline]
    pub fn create() -> io::Result<Self> {
        let base = if Path::new("/tmp").is_dir() {
            PathBuf::from("/tmp")
        } else {
            env::temp_dir()
        };
        let mut last = io::Error::new(io::ErrorKind::AlreadyExists, "no free temp dir name");
        for _ in 0..ATTEMPTS {
            let serial = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = base.join(format!("{SHORT_PREFIX}{}-{serial}", process::id()));
            #[cfg(unix)]
            let created = {
                use std::os::unix::fs::DirBuilderExt as _;
                fs::DirBuilder::new().mode(0o700).create(&dir)
            };
            #[cfg(not(unix))]
            let created = fs::DirBuilder::new().create(&dir);
            match created {
                Ok(()) => return Ok(Self(dir)),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => last = err,
                Err(err) => return Err(err),
            }
        }
        Err(last)
    }

    #[inline]
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ShortTmp {
    #[inline]
    fn drop(&mut self) {
        drop(remove_tree(&self.0));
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
