use dx_path::host::Os;
use std::fs;
use std::io::Error;
use std::path::Path;
use std::path::PathBuf;

pub(crate) const USER_ROOT: &str = "u";

pub(crate) const WORKSPACES: &str = "w";

pub(crate) const WORKSPACE: &str = "ws";

pub(crate) const HOME_DIR: &str = "home";

pub(crate) const REPOSITORY_CACHE: &str = "repository-cache";

pub(crate) const INSTALL: &str = "install";

pub(crate) const OUTPUT_ROOTS: &str = "out";

pub(crate) const REPO_CONTENTS: &str = "repo-contents";

const WORKSPACE_MARKERS: [&str; 4] = ["MODULE.bazel", "REPO.bazel", "WORKSPACE", "WORKSPACE.bazel"];

fn fnv1a(text: &str) -> u64 {
    text.to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

pub(crate) fn nested_root(
    os: Os,
    tmpdir: &Path,
    shared: Option<&Path>,
    usable: &dyn Fn(&Path) -> bool,
) -> PathBuf {
    match os {
        Os::Windows => windows_root(
            tmpdir,
            shared.filter(|dir| usable(&windows_root(tmpdir, Some(dir)))),
        ),
        _ => tmpdir.join("nested"),
    }
}

pub(crate) fn windows_root(tmpdir: &Path, shared: Option<&Path>) -> PathBuf {
    let hash = fnv1a(&tmpdir.to_string_lossy());
    let mut root = PathBuf::new();
    for component in shared.unwrap_or(tmpdir).components().take(2) {
        root.push(component);
    }
    root.join(format!("n{:06x}", hash >> 40i32))
}

pub(crate) fn output_user_root(os: Os, shared: Option<&Path>, home: &Path) -> PathBuf {
    match shared {
        Some(root) if !matches!(os, Os::Windows) => root
            .join(OUTPUT_ROOTS)
            .join(format!("{:016x}", fnv1a(&home.to_string_lossy()))),
        _ => home.join(USER_ROOT),
    }
}

pub(crate) fn output_base_flag(os: Os, home: &Path, dir: &Path) -> Option<String> {
    if !matches!(os, Os::Windows) {
        return None;
    }
    dir.ancestors()
        .find(|root| {
            WORKSPACE_MARKERS
                .iter()
                .any(|marker| root.join(marker).is_file())
        })
        .map(|root| windows_output_base(home, root))
}

pub(crate) const fn resets_home(os: Os) -> bool {
    matches!(os, Os::Windows)
}

pub(crate) fn windows_output_base(home: &Path, root: &Path) -> String {
    let hash = fnv1a(&dx_path::without_verbatim_str(&root.to_string_lossy()));
    format!(
        "--output_base={}",
        home.join(USER_ROOT)
            .join(format!("{:02x}", hash >> 56i32))
            .display()
    )
}

pub(crate) fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    fs::write(path, text).map_err(|error| format!("cannot write {}: {error}", path.display()))
}

pub(crate) fn remove_entry(os: Os, path: &Path) -> Result<(), Error> {
    fs::remove_file(path).or_else(|error| match os {
        Os::Windows => fs::remove_dir(path)
            .map_err(|dir_error| Error::new(error.kind(), format!("{error}; {dir_error}"))),
        _ => Err(error),
    })
}

#[inline]
pub fn reset(root: &Path) -> Result<(), String> {
    fs::create_dir_all(root)
        .map_err(|error| format!("cannot create {}: {error}", root.display()))?;
    let entries =
        fs::read_dir(root).map_err(|error| format!("cannot list {}: {error}", root.display()))?;
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let is_dir = fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_dir());
        let removed = if is_dir {
            dx_os_sys::fs::make_writable(&path);
            fs::remove_dir_all(&path)
        } else {
            remove_entry(Os::host(), &path)
        };
        removed.map_err(|error| format!("cannot remove {}: {error}", path.display()))?;
    }
    Ok(())
}

#[must_use]
#[inline]
pub fn install_base(shared: &Path, bazel: &Path) -> PathBuf {
    let digest = dx_digest::blake3_file(bazel)
        .unwrap_or_else(|_| dx_digest::blake3(bazel.as_os_str().as_encoded_bytes()));
    let key = dx_digest::to_hex(&digest);
    shared.join(INSTALL).join(key.get(..16).unwrap_or(&key))
}

pub(crate) fn wrapper_at(home: &Path) -> PathBuf {
    home.join("bin").join(dx_path::host::host_filename("bazel"))
}
