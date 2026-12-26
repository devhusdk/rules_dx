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
            make_writable(&target).unwrap_or_else(|error| panic!("{error}"));
        }
    }
}

#[cfg(unix)]
#[inline]
pub fn make_writable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = fs::metadata(path)
        .map_err(|error| format!("stat {}: {error}", path.display()))?
        .permissions()
        .mode();
    fs::set_permissions(path, Permissions::from_mode(mode | 0o200))
        .map_err(|error| format!("chmod u+w {}: {error}", path.display()))
}

#[cfg(not(unix))]
#[inline]
pub fn make_writable(path: &Path) -> Result<(), String> {
    dx_tool_sys::fs::make_writable(path);
    let readonly = fs::metadata(path)
        .map_err(|error| format!("stat {}: {error}", path.display()))?
        .permissions()
        .readonly();
    if readonly {
        return Err(format!("cannot make {} writable", path.display()));
    }
    Ok(())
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
