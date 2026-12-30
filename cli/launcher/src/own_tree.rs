use std::collections::HashSet;
use std::env::{current_dir, set_current_dir};
use std::ffi::OsString;
use std::fs::{self, DirBuilder};
use std::io;
use std::path::{Path, PathBuf};

use dx_path_resolve::Resolver;

pub(crate) struct OwnTree {
    pub env: Vec<(String, OsString)>,
    pub resolver: Resolver,
}

#[cfg(unix)]
pub(crate) fn symlink(original: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(original, at)
}

#[cfg(windows)]
pub(crate) fn symlink(original: &Path, at: &Path) -> io::Result<()> {
    use std::os::windows::fs::{symlink_dir, symlink_file};
    if original.is_dir() {
        return symlink_dir(original, at);
    }
    symlink_file(original, at)
}

fn is_script(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "sh" || extension == "bash")
}

fn mirror(from: &Path, to: &Path, copies: &HashSet<PathBuf>) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for found in fs::read_dir(from)? {
        let entry = found?;
        let source = entry.path();
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            mirror(&source, &target, copies)?;
        } else if (is_script(&source) || copies.contains(&source)) && source.is_file() {
            let _bytes: u64 = fs::copy(&source, &target)?;
        } else {
            let linked = fs::read_link(&source)
                .ok()
                .filter(|link| link.is_absolute());
            symlink(&linked.unwrap_or(source), &target)?;
        }
    }
    Ok(())
}

fn free_dirs(tmp: &Path) -> io::Result<(PathBuf, PathBuf)> {
    let mut number = 0u32;
    loop {
        let own_tmp = tmp.join(format!("t{number}"));
        match DirBuilder::new().create(&own_tmp) {
            Ok(()) => return Ok((tmp.join(format!("r{number}.runfiles")), own_tmp)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                number = number.saturating_add(1);
            }
            Err(error) => return Err(error),
        }
    }
}

pub(crate) fn enter(
    resolver: &Resolver,
    copies: &[String],
    env: &dyn Fn(&str) -> Option<OsString>,
) -> io::Result<Option<OwnTree>> {
    let ("RUNFILES_DIR", tree) = resolver.env() else {
        return Ok(None);
    };
    let (Some(tmp), Some(test_tree), None) = (
        env("TEST_TMPDIR"),
        env("TEST_SRCDIR"),
        env("BUILD_WORKSPACE_DIRECTORY"),
    ) else {
        return Ok(None);
    };
    let real_tree = tree.canonicalize()?;
    let linked = copies.iter().any(|key| real_tree.join(key).is_symlink());
    if !linked || Path::new(&test_tree).canonicalize().ok().as_ref() != Some(&real_tree) {
        return Ok(None);
    }
    let (own, own_tmp) = free_dirs(Path::new(&tmp))?;
    let scripts = copies.iter().map(|key| real_tree.join(key)).collect();
    mirror(&real_tree, &own, &scripts)?;
    if let Ok(inside) = current_dir()?.canonicalize()?.strip_prefix(&real_tree) {
        set_current_dir(own.join(inside))?;
    }
    let mut out = vec![
        ("TEST_SRCDIR".to_owned(), own.clone().into_os_string()),
        ("TEST_TMPDIR".to_owned(), own_tmp.into_os_string()),
    ];
    for name in ["JAVA_RUNFILES", "PYTHON_RUNFILES"] {
        if env(name).is_some() {
            out.push((name.to_owned(), own.clone().into_os_string()));
        }
    }
    Ok(Some(OwnTree {
        env: out,
        resolver: Resolver::for_tree(&own)?,
    }))
}
