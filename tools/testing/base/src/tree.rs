use dx_os_sys_core::fs::{link_dir, link_file};
use std::fs;
#[cfg(unix)]
use std::fs::Permissions;
use std::path::Path;

#[track_caller]
#[inline]
pub fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap_or_else(|error| panic!("create {}: {error}", to.display()));
    for entry in
        fs::read_dir(from).unwrap_or_else(|error| panic!("read {}: {error}", from.display()))
    {
        let entry = entry.unwrap_or_else(|error| panic!("entry of {}: {error}", from.display()));
        let source = entry.path();
        let target = to.join(entry.file_name());
        let kind = entry
            .file_type()
            .unwrap_or_else(|error| panic!("type of {}: {error}", source.display()));
        if kind.is_symlink() {
            let destination = fs::read_link(&source)
                .unwrap_or_else(|error| panic!("readlink {}: {error}", source.display()));
            symlink(&destination, &target, &source);
        } else if kind.is_dir() {
            copy_tree(&source, &target);
        } else {
            let _unused = fs::copy(&source, &target)
                .unwrap_or_else(|error| panic!("copy {}: {error}", source.display()));
            make_writable(&target);
        }
    }
}

#[cfg(unix)]
#[track_caller]
fn make_writable(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = fs::metadata(path)
        .unwrap_or_else(|error| panic!("stat {}: {error}", path.display()))
        .permissions()
        .mode();
    fs::set_permissions(path, Permissions::from_mode(mode | 0o200))
        .unwrap_or_else(|error| panic!("chmod {}: {error}", path.display()));
}

#[cfg(not(unix))]
#[track_caller]
fn make_writable(path: &Path) {
    dx_tool_sys::fs::make_writable(path);
    let readonly = fs::metadata(path)
        .unwrap_or_else(|error| panic!("stat {}: {error}", path.display()))
        .permissions()
        .readonly();
    assert!(!readonly, "cannot make {} writable", path.display());
}

#[track_caller]
#[inline]
pub fn symlink(destination: &Path, link: &Path, source: &Path) {
    let made = if source.is_dir() {
        link_dir(destination, link)
    } else if cfg!(windows) {
        link_file(source, link)
    } else {
        link_file(destination, link)
    };
    made.unwrap_or_else(|error| panic!("link {}: {error}", source.display()));
}
