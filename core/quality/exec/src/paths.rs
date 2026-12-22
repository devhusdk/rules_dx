use std::fs::{self, DirEntry};
use std::io;
use std::path::{Component, Path, PathBuf};

#[inline]
pub fn directory_files(rel: &str, dir: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let mut children: Vec<DirEntry> = fs::read_dir(dir)?.collect::<io::Result<_>>()?;
    children.sort_by_key(DirEntry::file_name);
    let mut out = Vec::with_capacity(children.len());
    for child in children {
        let child_rel = format!("{rel}/{}", child.file_name().to_string_lossy());
        let path = child.path();
        if path.is_dir() {
            out.extend(directory_files(&child_rel, &path)?);
        } else {
            out.push((child_rel, path));
        }
    }
    Ok(out)
}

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
    use super::{directory_files, lexical_normal};
    use std::fs;
    use std::path::Path;

    #[test]
    fn a_directory_is_listed_file_by_file_in_sorted_order() {
        let dir = dx_test_scratch::tempdir("dx-quality-");
        fs::create_dir_all(dir.path().join("sub")).expect("layout");
        for rel in ["b.beam", "a.app", "sub/c.beam"] {
            fs::write(dir.path().join(rel), rel).expect("file");
        }
        let read: Vec<(String, String)> = directory_files("ebin", dir.path())
            .expect("listing")
            .into_iter()
            .map(|(rel, path)| (rel, fs::read_to_string(path).expect("listed file")))
            .collect();
        assert_eq!(
            read,
            [
                ("ebin/a.app".to_owned(), "a.app".to_owned()),
                ("ebin/b.beam".to_owned(), "b.beam".to_owned()),
                ("ebin/sub/c.beam".to_owned(), "sub/c.beam".to_owned()),
            ]
        );
    }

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
