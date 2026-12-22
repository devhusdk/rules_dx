use super::{wheel_bytes, wheel_bytes_with};
use crate::pypi::wheel::pypi_check_pair;
use crate::test_support::scratch_dir;
use core::fmt::Write as _;
use std::fs;

fn wheel_file(tags: &[&str], purelib: bool) -> String {
    let mut text = format!("Wheel-Version: 1.0\nRoot-Is-Purelib: {purelib}\n");
    for tag in tags {
        writeln!(text, "Tag: {tag}").unwrap_or_default();
    }
    text
}

fn wheel_error(name: &str, bytes: &[u8]) -> String {
    let scratch = scratch_dir();
    let wheel = scratch.path().join(name);
    fs::write(&wheel, bytes).expect("wheel");
    pypi_check_pair(&wheel, None)
        .expect_err("rejected")
        .to_string()
}

#[test]
fn pypi_rejects_native_file_in_none_any_wheel() {
    let bytes = wheel_bytes(&["pkg/_core.so"]);
    assert_eq!(
        wheel_error("pkg-1.0-py3-none-any.whl", &bytes),
        "wheel pkg-1.0-py3-none-any.whl is tagged none-any but contains pkg/_core.so"
    );
    let scratch = scratch_dir();
    let wheel = scratch.path().join("pkg-1.0-cp312-cp312-linux_x86_64.whl");
    let tagged = wheel_file(&["cp312-cp312-linux_x86_64"], false);
    fs::write(&wheel, wheel_bytes_with(&["pkg/_core.so"], Some(&tagged))).expect("wheel");
    let _success = pypi_check_pair(&wheel, None).expect("expected success");
}

#[test]
fn pypi_rejects_tag_missing_from_wheel_file() {
    let metadata = wheel_file(&["cp312-cp312-linux_x86_64"], false);
    let bytes = wheel_bytes_with(&["pkg/_core.so"], Some(&metadata));
    let error = wheel_error("pkg-1.0-cp311-cp311-linux_x86_64.whl", &bytes);
    assert!(error.contains("named cp311-cp311-linux_x86_64"), "{error}");
}

#[test]
fn pypi_rejects_native_wheel_marked_purelib() {
    let metadata = wheel_file(&["cp312-cp312-linux_x86_64"], true);
    let bytes = wheel_bytes_with(&["pkg/_core.so"], Some(&metadata));
    let error = wheel_error("pkg-1.0-cp312-cp312-linux_x86_64.whl", &bytes);
    assert!(error.contains("Root-Is-Purelib: true"), "{error}");
}

#[test]
fn pypi_rejects_extension_built_for_other_python() {
    let metadata = wheel_file(&["cp311-cp311-linux_x86_64"], false);
    let bytes = wheel_bytes_with(
        &["pkg/_core.cpython-312-x86_64-linux-gnu.so"],
        Some(&metadata),
    );
    assert_eq!(
        wheel_error("pkg-1.0-cp311-cp311-linux_x86_64.whl", &bytes),
        "wheel pkg-1.0-cp311-cp311-linux_x86_64.whl is tagged cp311 but contains pkg/_core.cpython-312-x86_64-linux-gnu.so built for cp312"
    );
}

#[test]
fn pypi_accepts_a_pyd_in_a_windows_wheel() {
    let scratch = scratch_dir();
    let windows = scratch.path().join("pkg-1.0-cp312-cp312-win_amd64.whl");
    let metadata = wheel_file(&["cp312-cp312-win_amd64"], false);
    let bytes = wheel_bytes_with(&["pkg/_core.cp312-win_amd64.pyd"], Some(&metadata));
    fs::write(&windows, &bytes).expect("wheel");
    let _success_1337 = pypi_check_pair(&windows, None).expect("expected success");
}

#[test]
fn pypi_rejects_an_extension_of_another_platform_or_abi() {
    for (tag, file, want) in [
        ("cp312-cp312-linux_x86_64", "pkg/_core.pyd", ""),
        ("cp312-cp312-win_amd64", "pkg/_core.so", ""),
        (
            "cp312-cp312-linux_x86_64",
            "pkg/_core.abi3.so",
            " built for abi3",
        ),
    ] {
        let bytes = wheel_bytes_with(&[file], Some(&wheel_file(&[tag], false)));
        let error = wheel_error(&format!("pkg-1.0-{tag}.whl"), &bytes);
        assert!(error.contains(&format!("contains {file}{want}")), "{error}");
    }
}

#[test]
fn pypi_accepts_dotted_filename_tags_covered_by_wheel_file() {
    let scratch = scratch_dir();
    let wheel = scratch.path().join("pkg-1.0-py3-none-any.whl");
    let metadata = wheel_file(&["py2-none-any", "py3-none-any"], false);
    fs::write(&wheel, wheel_bytes_with(&[], Some(&metadata))).expect("wheel");
    let _success = pypi_check_pair(&wheel, None).expect("expected success");
}

#[test]
fn pypi_rejects_build_only_file() {
    let bytes = wheel_bytes(&["pkg/include/pkg.h"]);
    assert_eq!(
        wheel_error("pkg-1.0-py3-none-any.whl", &bytes),
        "wheel pkg-1.0-py3-none-any.whl ships build-only file pkg/include/pkg.h"
    );
}

#[test]
fn pypi_rejects_non_zip_wheel() {
    let error = wheel_error("pkg-1.0-py3-none-any.whl", b"not a zip");
    assert!(error.contains("is not a zip file"), "{error}");
}
