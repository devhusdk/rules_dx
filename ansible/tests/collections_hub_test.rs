use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn find(dir: &Path, suffix: &Path) -> Option<PathBuf> {
    for entry in fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("read {}: {error}", dir.display()))
        .flatten()
    {
        let path = entry.path();
        if path.ends_with(suffix) {
            return Some(path);
        }
        if path.is_dir()
            && let Some(found) = find(&path, suffix)
        {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{Path, PathBuf, env, find};

    #[test]
    fn hub_has_dxtest_tiny() {
        let root = PathBuf::from(env::var_os("TEST_SRCDIR").expect("TEST_SRCDIR"));
        let manifest = find(
            &root,
            Path::new("ansible_collections/ansible/posix/MANIFEST.json"),
        )
        .expect("hub has no ansible.posix MANIFEST.json");
        let base = manifest.parent().expect("manifest dir");
        assert!(
            base.join("plugins/modules/acl.py").is_file(),
            "hub is missing acl.py"
        );
    }
}
