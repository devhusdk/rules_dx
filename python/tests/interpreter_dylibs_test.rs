use dx_testing::CommandExt as _;
use dx_testing_artifacts::macho::{links, unresolved_loads};
use std::path::{Path, PathBuf};
use std::process::Command;

const REPO: &str = "+python+python_3_12_aarch64_apple_darwin";
const MODULES: &str = "import ctypes, decimal, hashlib, lzma, readline, sqlite3, ssl, zlib";

fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read runfiles").flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, found);
        } else {
            found.push(path);
        }
    }
}

fn interpreter_images() -> Vec<PathBuf> {
    let mut files = Vec::new();
    walk(
        &dx_testing::rlocation(REPO).expect("interpreter repository is in the runfiles"),
        &mut files,
    );
    let images: Vec<PathBuf> = files
        .into_iter()
        .filter(|path| links(path).is_some())
        .collect();
    assert!(
        !images.is_empty(),
        "no Mach-O image of {REPO} in the runfiles"
    );
    images
}

#[test]
fn interpreter_dylibs_are_runfiles_inputs() {
    assert_eq!(unresolved_loads(interpreter_images()), Vec::<String>::new());
}

#[test]
fn interpreter_imports_native_modules() {
    let python = interpreter_images()
        .into_iter()
        .find(|path| path.ends_with("bin/python3.12"))
        .expect("bin/python3.12 is not in the runfiles");
    let done = Command::new(python)
        .args(["-I", "-c", MODULES])
        .run_output()
        .expect("run python");
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
}
