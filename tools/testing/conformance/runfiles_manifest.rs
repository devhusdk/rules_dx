//! Builds a runfiles manifest for subjects that only get a runfiles tree.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// Strips a trailing `.exe` (any case) so launcher names compare equal across platforms.
pub(in crate) fn launcher_stem(name: &str) -> &str {
    match name.len().checked_sub(4) {
        Some(cut)
            if name.is_char_boundary(cut)
                && name
                    .get(cut..)
                    .expect("string slice within bounds")
                    .eq_ignore_ascii_case(".exe") =>
        {
            name.get(..cut).expect("string slice within bounds")
        }
        _ => name,
    }
}

/// Returns the manifest named by `RUNFILES_MANIFEST_FILE`, or writes one under `tmp` from the
/// `runfiles` tree.
pub(in crate) fn manifest_file(runfiles: &str, tmp: &Path) -> PathBuf {
    if let Ok(manifest) = env::var("RUNFILES_MANIFEST_FILE") {
        return manifest.into();
    }
    let root = Path::new(runfiles);
    let mut lines = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir)
            .expect("runfiles must be readable")
            .flatten()
        {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            let (Ok(real), Ok(relative)) = (path.canonicalize(), path.strip_prefix(root)) else {
                continue;
            };
            if relative == Path::new("MANIFEST") {
                continue;
            }
            let key: Vec<_> = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect();
            lines.push(format!("{} {}", key.join("/"), manifest_target(&real)));
        }
    }
    lines.sort();
    let manifest = tmp.join("runfiles.manifest");
    let mut text = lines.join("\n");
    text.push('\n');
    fs::write(&manifest, text).expect("manifest must be writable");
    manifest
}

fn manifest_target(path: &Path) -> String {
    let text = dx_testing::without_verbatim(path)
        .to_string_lossy()
        .into_owned();
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::{Path, launcher_stem, manifest_target};

    #[test]
    fn launcher_stem_strips_exe() {
        assert_eq!(launcher_stem("hello.exe"), "hello");
        assert_eq!(launcher_stem("hello.EXE"), "hello");
        assert_eq!(launcher_stem("hello"), "hello");
        assert_eq!(launcher_stem("a.b/hello"), "a.b/hello");
    }

    #[test]
    fn manifest_target_drops_verbatim_prefix() {
        let target = |text: &str| manifest_target(Path::new(text));
        assert_eq!(target("/a/b"), "/a/b");
        if cfg!(windows) {
            assert_eq!(target(r"\\?\D:\_bazel\x"), "D:/_bazel/x");
            assert_eq!(target(r"\\?\UNC\host\share\x"), "//host/share/x");
        } else {
            assert_eq!(target(r"\\?\D:/x"), "D:/x");
            assert_eq!(target(r"\\?\UNC\host\share/x"), r"\\host\share/x");
        }
    }
}
