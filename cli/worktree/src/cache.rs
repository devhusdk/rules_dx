use std::fs;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use dx_path::state;

const TAG_NAME: &str = "CACHEDIR.TAG";

const TAG_SIGNATURE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";

pub(crate) fn slot_caches(slot: &Path) -> Vec<PathBuf> {
    let local = state::local_dir(slot);
    if !local
        .ancestors()
        .take_while(|step| *step != slot)
        .all(is_real_dir)
    {
        return Vec::new();
    }
    let mut found = tagged_children(&local, &state::LOCAL_ENTRIES);
    found.sort();
    found
}

fn tagged_children(dir: &Path, skip: &[&str]) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| !skip.contains(&name))
        })
        .map(|entry| entry.path())
        .filter(|path| is_real_dir(path) && tagged(path))
        .collect()
}

fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

fn tagged(dir: &Path) -> bool {
    let tag = dir.join(TAG_NAME);
    if !fs::symlink_metadata(&tag).is_ok_and(|meta| meta.is_file()) {
        return false;
    }
    let mut head = vec![0u8; TAG_SIGNATURE.len()];
    File::open(&tag)
        .and_then(|mut file| file.read_exact(&mut head))
        .is_ok()
        && head == TAG_SIGNATURE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(dir: &Path) {
        let _tag = dx_testing::write_at(
            dir,
            TAG_NAME,
            "Signature: 8a477f597d28d172789f06886806bc55\n# cache\n",
        );
    }

    #[test]
    fn finds_tagged_children_only() {
        let temp = dx_test_scratch::tempdir("dx-worktree-cache-");
        let local = state::local_dir(temp.path());
        tag(&local.join("launcher"));
        fs::create_dir_all(local.join("plain")).unwrap();
        assert_eq!(slot_caches(temp.path()), vec![local.join("launcher")]);
    }

    #[test]
    fn ignores_wrong_signature_and_short_tags() {
        let temp = dx_test_scratch::tempdir("dx-worktree-cache-");
        let local = state::local_dir(temp.path());
        for (name, text) in [
            ("a", "Signature: 00000000000000000000000000000000\n"),
            ("b", "Sig"),
        ] {
            let _tag = dx_testing::write_at(&local.join(name), TAG_NAME, text);
        }
        assert_eq!(slot_caches(temp.path()), Vec::<PathBuf>::new());
    }

    #[cfg(unix)]
    #[test]
    fn ignores_a_tag_that_is_a_symlink() {
        let temp = dx_test_scratch::tempdir("dx-worktree-cache-");
        let local = state::local_dir(temp.path());
        let elsewhere = temp.path().join("elsewhere");
        tag(&elsewhere);
        for (name, target) in [("valid", TAG_NAME), ("dangling", "gone")] {
            fs::create_dir_all(local.join(name)).unwrap();
            std::os::unix::fs::symlink(elsewhere.join(target), local.join(name).join(TAG_NAME))
                .unwrap();
        }
        assert_eq!(slot_caches(temp.path()), Vec::<PathBuf>::new());
    }

    #[test]
    fn ignores_managed_directories() {
        let temp = dx_test_scratch::tempdir("dx-worktree-cache-");
        tag(&state::local_dir(temp.path()));
        for name in state::LOCAL_ENTRIES {
            tag(&state::local_dir(temp.path()).join(name));
        }
        assert_eq!(slot_caches(temp.path()), Vec::<PathBuf>::new());
    }

    #[test]
    fn does_not_descend_below_children() {
        let temp = dx_test_scratch::tempdir("dx-worktree-cache-");
        tag(&state::local_dir(temp.path()).join("a").join("b"));
        assert_eq!(slot_caches(temp.path()), Vec::<PathBuf>::new());
    }

    #[test]
    fn never_follows_symlinks() {
        let temp = dx_test_scratch::tempdir("dx-worktree-cache-");
        let real = temp.path().join("elsewhere");
        tag(&real);
        let local = state::local_dir(&temp.path().join("slot"));
        fs::create_dir_all(&local).unwrap();
        dx_os_sys_core::fs::link_dir(&real, &local.join("link")).unwrap();
        assert_eq!(
            slot_caches(&temp.path().join("slot")),
            Vec::<PathBuf>::new()
        );

        let other = temp.path().join("other");
        let linked = state::local_dir(&other);
        fs::create_dir_all(linked.parent().unwrap()).unwrap();
        dx_os_sys_core::fs::link_dir(real.parent().unwrap(), &linked).unwrap();
        tag(&real.join("c"));
        assert_eq!(slot_caches(&other), Vec::<PathBuf>::new());

        let shared = temp.path().join("shared");
        tag(&shared.join("dx").join("launcher"));
        let third = temp.path().join("third");
        fs::create_dir_all(&third).unwrap();
        dx_os_sys_core::fs::link_dir(&shared, &third.join(state::CACHE_DIR)).unwrap();
        assert_eq!(slot_caches(&third), Vec::<PathBuf>::new());
    }
}
