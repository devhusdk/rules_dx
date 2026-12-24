use std::ffi::OsStr;
use std::io;
use std::path::Path;

use dx_atomic_fs::{PointerKind, replace_pointer};
use dx_path::host::{Os, host_filename_for};

#[inline]
pub fn link<N: AsRef<OsStr>>(dir: &Path, link_name: N, target: &Path) -> io::Result<()> {
    let name = link_name.as_ref();
    let kind = kind_of(target);
    link_exact(dir, name, target)?;
    if let Some(exe) = exe_alias(Os::host(), &name.to_string_lossy(), kind) {
        replace_pointer(target, &dir.join(exe), kind)?;
    }
    Ok(())
}

pub(crate) fn link_exact(dir: &Path, name: &OsStr, target: &Path) -> io::Result<()> {
    replace_pointer(target, &dir.join(name), kind_of(target))
}

fn kind_of(target: &Path) -> PointerKind {
    if target.is_dir() {
        PointerKind::Directory
    } else {
        PointerKind::File
    }
}

fn exe_alias(os: Os, name: &str, kind: PointerKind) -> Option<String> {
    (os == Os::Windows && kind == PointerKind::File).then(|| host_filename_for(name, os))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_alias_exists_only_for_windows_files() {
        assert_eq!(
            exe_alias(Os::Windows, "dx", PointerKind::File).as_deref(),
            Some("dx.exe")
        );
        assert_eq!(exe_alias(Os::Windows, "dx", PointerKind::Directory), None);
        assert_eq!(exe_alias(Os::Linux, "dx", PointerKind::File), None);
        assert_eq!(exe_alias(Os::Macos, "dx", PointerKind::File), None);
    }

    #[test]
    fn link_replaces_the_old_target() {
        let scratch = dx_test_scratch::tempdir("dx-ide-link-");
        let first = scratch.path().join("first");
        let second = scratch.path().join("second");
        std::fs::create_dir_all(&first).expect("first");
        std::fs::create_dir_all(&second).expect("second");
        let dir = scratch.path().join("out");
        link(&dir, "lib", &first).expect("link");
        link(&dir, "lib", &second).expect("relink");
        assert_eq!(std::fs::read_link(dir.join("lib")).expect("read"), second);
        scratch.close().expect("cleanup");
    }
}
