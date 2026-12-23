use std::path::{Component, Path, PathBuf};

#[inline]
#[must_use]
pub fn lexical_normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                let _unused = out.pop();
            }
            other @ (Component::Prefix(_) | Component::RootDir | Component::Normal(_)) => {
                out.push(other.as_os_str());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::lexical_normal;
    use std::path::Path;

    #[test]
    fn dots_fold_without_reading_the_file_system() {
        for (path, folded) in [
            ("a/./b", "a/b"),
            ("a/b/../c", "a/c"),
            ("a/../../b", "b"),
            ("/work/x/../../y", "/y"),
        ] {
            assert_eq!(lexical_normal(Path::new(path)), Path::new(folded), "{path}");
        }
    }
}
