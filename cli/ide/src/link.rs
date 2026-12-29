use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::Path;

use dx_atomic_fs::{PointerKind, replace_pointer};
use dx_path::host::{Os, host_filename_for};
use dx_path::without_verbatim;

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

pub(crate) fn link_clangd(dir: &Path, clangd: &Path) -> io::Result<()> {
    link(dir, "clangd", clangd)?;
    let binary = fs::canonicalize(clangd)?;
    let Some(headers) = binary
        .parent()
        .and_then(Path::parent)
        .map(|root| root.join("lib").join("clang"))
    else {
        return Ok(());
    };
    if !headers.try_exists()? {
        return Ok(());
    }
    link(
        &dir.with_file_name("lib"),
        "clang",
        &without_verbatim(&headers),
    )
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
    fn clangd_finds_its_headers_next_to_the_linked_binary() {
        let scratch = dx_test_scratch::tempdir("dx-ide-clangd-");
        let toolchain = scratch.path().join("toolchain");
        let include = toolchain.join("lib/clang/23/include");
        fs::create_dir_all(&include).expect("include");
        fs::create_dir_all(toolchain.join("bin")).expect("bin");
        dx_test_scratch::write_file(&include, "stddef.h", "header");
        dx_test_scratch::write_file(&toolchain.join("bin"), "clangd", "binary");
        let dir = scratch.path().join("out/bin");
        link_clangd(&dir, &toolchain.join("bin/clangd")).expect("link");
        link_clangd(&dir, &toolchain.join("bin/clangd")).expect("relink");
        let found = dir.join("../lib/clang/23/include/stddef.h");
        assert_eq!(fs::read_to_string(found).expect("header"), "header");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn link_replaces_the_old_target() {
        let scratch = dx_test_scratch::tempdir("dx-ide-link-");
        let first = scratch.path().join("first");
        let second = scratch.path().join("second");
        fs::create_dir_all(&first).expect("first");
        fs::create_dir_all(&second).expect("second");
        let dir = scratch.path().join("out");
        link(&dir, "lib", &first).expect("link");
        link(&dir, "lib", &second).expect("relink");
        assert_eq!(fs::read_link(dir.join("lib")).expect("read"), second);
        scratch.close().expect("cleanup");
    }
}
