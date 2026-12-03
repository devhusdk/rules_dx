#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

use std::path::Path;
use std::process::Command;

fn repo() -> (dx_test_scratch::TempDir, std::path::PathBuf) {
    let sandbox = dx_test_scratch::scratch("clean-tree").expect("scratch");
    let root = sandbox.path().join("repo");
    dx_test_scratch::write(&root, ".gitignore", "/e2e/consumer/.dx/\n").expect("write");
    dx_test_scratch::write(&root, "e2e/consumer/MODULE.bazel", "module(name = \"c\")\n")
        .expect("write");
    let git = |args: &[&str]| dx_test_scratch::git(&root, sandbox.path(), args).expect("git");
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "init"]);
    (sandbox, root)
}

fn run(sandbox: &Path, root: &Path) -> (i32, String) {
    let mut command = Command::new(dx_testing::env_file("DX_NODE"));
    command
        .arg(dx_testing::env_file("DX_CLEAN_CJS"))
        .current_dir(root)
        .env("INPUT_PATH", "e2e/consumer");
    dx_test_scratch::isolate_git(&mut command, sandbox);
    if let Some(dir) = dx_test_scratch::git_program()
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
    {
        let mut path = std::ffi::OsString::from(dir);
        path.push(if cfg!(windows) { ";" } else { ":" });
        path.push(std::env::var_os("PATH").unwrap_or_default());
        command.env("PATH", path);
    }
    let done = command.output().expect("run node");
    let mut output = String::from_utf8_lossy(&done.stdout).into_owned();
    output.push_str(&String::from_utf8_lossy(&done.stderr));
    (done.status.code().unwrap_or(-1), output)
}

#[test]
fn a_tree_with_only_ignored_output_passes() {
    let (sandbox, root) = repo();
    dx_test_scratch::write(&root, "e2e/consumer/.dx/bazelrc", "").expect("write");
    let (code, output) = run(sandbox.path(), &root);
    assert_eq!(code, 0, "{output}");
}

#[test]
fn a_changed_tracked_file_fails() {
    let (sandbox, root) = repo();
    dx_test_scratch::write(&root, "e2e/consumer/MODULE.bazel", "changed\n").expect("write");
    let (code, output) = run(sandbox.path(), &root);
    assert_eq!(code, 1, "{output}");
    assert!(output.contains("::error::e2e/consumer changed"), "{output}");
    assert!(output.contains("MODULE.bazel"), "{output}");
}

#[test]
fn a_new_untracked_file_fails() {
    let (sandbox, root) = repo();
    dx_test_scratch::write(&root, "e2e/consumer/third_party/new.patch", "").expect("write");
    let (code, output) = run(sandbox.path(), &root);
    assert_eq!(code, 1, "{output}");
    assert!(output.contains("third_party/new.patch"), "{output}");
}

#[test]
fn a_change_outside_the_path_passes() {
    let (sandbox, root) = repo();
    dx_test_scratch::write(&root, "elsewhere.txt", "").expect("write");
    let (code, output) = run(sandbox.path(), &root);
    assert_eq!(code, 0, "{output}");
}
