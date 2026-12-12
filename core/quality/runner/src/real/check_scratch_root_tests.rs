use super::without_scratch_root;
use dx_path_core::host::Os;
use std::path::Path;

#[test]
fn scratch_root_is_dropped_in_the_native_spelling() {
    let root = if Os::host() == Os::Windows {
        r"D:\s\dx-scratch-a"
    } else {
        "/s/dx-scratch-a"
    };
    let sep = std::path::MAIN_SEPARATOR;
    let message = format!("originally at: {root}{sep}m{sep}a.fbs:2");
    assert_eq!(
        without_scratch_root(&message, Path::new(root)),
        format!("originally at: m{sep}a.fbs:2")
    );
}

#[test]
fn verbatim_scratch_root_is_dropped_in_forward_slashes() {
    let root = Path::new(r"\\?\D:\s\dx-scratch-a");
    assert_eq!(
        without_scratch_root("at: //?/D:/s/dx-scratch-a/m/a.fbs:2", root),
        "at: m/a.fbs:2"
    );
}
