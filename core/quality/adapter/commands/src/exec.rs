use dx_atomic_fs_core::{
    EntryKind, LinkPolicy, Mechanism, classify, materialize_file, write_scratch,
};
use dx_path_core::host::Os;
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
#[path = "exec_tests.rs"]
mod tests;
