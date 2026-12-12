use crate::command::apply_env_at;
use std::env;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

#[test]
fn macos_commands_find_the_system_tools_patch_cmds_use() {
    let mut command = Command::new("/x");
    apply_env_at(Path::new("/h"), &mut command, &[], &[]);
    let path = command
        .get_envs()
        .find_map(|(key, value)| (key == "PATH").then_some(value).flatten())
        .expect("PATH")
        .to_owned();
    let dirs: Vec<PathBuf> = env::split_paths(&path).collect();
    assert!(dirs.contains(&PathBuf::from("/bin")), "{dirs:?}");
    assert!(dirs.contains(&PathBuf::from("/usr/bin")), "{dirs:?}");
    let scratch = dx_test_scratch::tempdir("nested-patch-cmd-");
    let work = scratch.path().join("Contents/Home");
    fs::create_dir_all(&work).expect("mkdir");
    fs::write(work.join("release"), "").expect("write");
    let mut run = Command::new("/bin/bash");
    let _unused = run
        .env_clear()
        .env("PATH", &path)
        .current_dir(scratch.path())
        .args(["-c", "ln -s Contents/Home/* ."]);
    let out = dx_testing::CommandExt::run_output(&mut run).expect("bash");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(scratch.path().join("release").exists());
}
