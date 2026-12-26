use core::time::Duration;
use dx_tool_sys::fs::{create_unique_dir, make_writable, remove_tree};
use std::env;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::thread;

const PREFIX: &str = "dx-scratch-";
pub const SHORT_PREFIX: &str = "dxtmp-";
const REMOVE_BACKOFF_MS: [u64; 6] = [10, 50, 100, 250, 500, 1000];
const ERROR_SHARING_VIOLATION: i32 = 32;
const NAMED_BLOCKERS: usize = 5;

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
                Ok(()) | Err(_) => break,
            }
            make_writable(&self.root);
            outcome = fs::remove_dir_all(&self.root);
            if outcome.is_ok() {
                return outcome;
            }
            thread::sleep(Duration::from_millis(delay));
        }
        outcome.map_err(|err| unremoved(&self.root, &err))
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
        let dir = create_unique_dir(parent, PREFIX, &fs::DirBuilder::new())?;
        Ok(Self {
            root: canonical_root(&dir)?,
        })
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
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt as _;
            let mut builder = fs::DirBuilder::new();
            let _builder = builder.mode(0o700);
            builder
        };
        #[cfg(not(unix))]
        let builder = fs::DirBuilder::new();
        create_unique_dir(&base, SHORT_PREFIX, &builder).map(Self)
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

fn unremoved(root: &Path, error: &io::Error) -> io::Error {
    let mut left = Vec::new();
    leftovers(root, &mut left);
    let mut blockers: Vec<String> = left
        .iter()
        .filter_map(|path| blocker(path))
        .take(NAMED_BLOCKERS)
        .collect();
    if blockers.is_empty()
        && let Some(first) = left.first()
    {
        let unused = if cfg!(windows) {
            " and no other process uses it"
        } else {
            ""
        };
        blockers.push(format!("{} is left{unused}", first.display()));
    }
    blockers.insert(0, format!("remove {}: {error}", root.display()));
    io::Error::new(error.kind(), blockers.join("; "))
}

fn leftovers(path: &Path, found: &mut Vec<PathBuf>) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return;
    };
    if !metadata.is_dir() {
        found.push(path.to_owned());
        return;
    }
    let before = found.len();
    for entry in fs::read_dir(path).into_iter().flatten().flatten() {
        leftovers(&entry.path(), found);
    }
    if found.len() == before {
        found.push(path.to_owned());
    }
}

#[cfg(windows)]
fn blocker(path: &Path) -> Option<String> {
    use dx_tool_sys::win32::{other_file_users, processes};
    if path.is_dir() {
        return None;
    }
    let users = match other_file_users(path) {
        Ok(users) => users,
        Err(err) => return Some(format!("{} has unknown users: {err}", path.display())),
    };
    if users.is_empty() {
        return None;
    }
    let running = processes().unwrap_or_default();
    let named: Vec<String> = users
        .iter()
        .map(|pid| {
            let exe = running
                .iter()
                .find(|entry| entry.pid == *pid)
                .map_or("unknown", |entry| entry.exe.as_str());
            format!("{exe} (pid {pid})")
        })
        .collect();
    Some(format!(
        "{} is in use by {}",
        path.display(),
        named.join(", ")
    ))
}

#[cfg(not(windows))]
const fn blocker(_path: &Path) -> Option<String> {
    None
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
