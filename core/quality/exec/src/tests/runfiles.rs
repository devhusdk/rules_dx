use super::{command, copy_executable, plan, run_plan, stage, step, temp};
use crate::launcher;
use crate::schema::{EXECROOT, Runfiles};
use dx_testing::fake_tool;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn a_runfiles_command_points_the_program_at_the_tree_beside_it() {
    let root = temp("runfiles");
    let tool = PathBuf::from(fake_tool());
    let name = tool.file_name().expect("tool name").to_owned();
    let copied = root.join("bin").join(&name);
    fs::create_dir_all(root.join("bin")).expect("bin");
    copy_executable(&tool, &copied).expect("copy tool");
    let mut tree_name = name;
    tree_name.push(".runfiles");
    let tree = root.join("bin").join(tree_name);
    fs::create_dir_all(&tree).expect("tree");
    let mut only = stage(&["a.toml"], None);
    let mut check = command("env");
    check.argv = vec![
        copied.to_str().expect("utf8").to_owned(),
        "env".to_owned(),
        "RUNFILES_DIR".to_owned(),
    ];
    check.runfiles = Runfiles::Own;
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "A")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    let under = tree.strip_prefix(&root).expect("under the exec root");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim_end(),
        Path::new(EXECROOT).join(under).to_str().expect("utf8")
    );
}

#[test]
fn a_relative_program_runs_from_the_exec_root() {
    let root = temp("relative_program");
    let tool = PathBuf::from(fake_tool());
    let name = tool.file_name().expect("tool name").to_str().expect("utf8");
    fs::create_dir_all(root.join("bin")).expect("bin");
    copy_executable(&tool, &root.join("bin").join(name)).expect("copy tool");
    let mut only = stage(&["a.toml"], None);
    let mut check = command("env");
    check.argv = vec![
        format!("bin/{name}"),
        "env".to_owned(),
        "DX_GIVEN".to_owned(),
    ];
    check.env.push(("DX_GIVEN".to_owned(), "ran".to_owned()));
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "A")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim_end(), "ran");
}

#[test]
fn an_own_if_present_command_points_the_program_at_its_manifest() {
    let root = temp("runfiles_spawn_manifest");
    let tool = PathBuf::from(fake_tool());
    let name = tool.file_name().expect("tool name").to_owned();
    let copied = root.join("bin").join(&name);
    fs::create_dir_all(root.join("bin")).expect("bin");
    copy_executable(&tool, &copied).expect("copy tool");
    let mut manifest_name = name;
    manifest_name.push(".runfiles_manifest");
    let manifest = root.join("bin").join(manifest_name);
    fs::write(&manifest, "").expect("manifest");
    let mut only = stage(&["a.toml"], None);
    let mut check = command("env");
    check.argv = vec![
        copied.to_str().expect("utf8").to_owned(),
        "env".to_owned(),
        "RUNFILES_MANIFEST_FILE".to_owned(),
    ];
    check.runfiles = Runfiles::OwnIfPresent;
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "A")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    let under = manifest.strip_prefix(&root).expect("under the exec root");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim_end(),
        Path::new(EXECROOT).join(under).to_str().expect("utf8")
    );
}

#[test]
fn runfiles_the_command_declares_win_over_those_beside_the_program() {
    let root = temp("runfiles_declared");
    let tool = PathBuf::from(fake_tool());
    let name = tool.file_name().expect("tool name").to_owned();
    let copied = root.join("bin").join(&name);
    fs::create_dir_all(root.join("bin")).expect("bin");
    copy_executable(&tool, &copied).expect("copy tool");
    let mut manifest_name = name;
    manifest_name.push(".runfiles_manifest");
    fs::write(root.join("bin").join(manifest_name), "").expect("manifest");
    let mut only = stage(&["a.toml"], None);
    let mut check = command("env");
    check.argv = vec![
        copied.to_str().expect("utf8").to_owned(),
        "env".to_owned(),
        "RUNFILES_MANIFEST_FILE".to_owned(),
    ];
    check
        .env
        .push(("RUNFILES_MANIFEST_FILE".to_owned(), "/t/m".to_owned()));
    check.runfiles = Runfiles::Own;
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "A")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim_end(), "/t/m");
}

#[test]
fn own_runfiles_prefer_the_manifest_beside_the_program() {
    let root = temp("runfiles_manifest");
    let program = root.join("tool");
    let tree = root.join("tool.runfiles");
    let manifest = root.join("tool.runfiles_manifest");
    let own = || launcher::runfiles_env(Runfiles::Own, &program);
    assert_eq!(
        own(),
        vec![(
            OsString::from("RUNFILES_MANIFEST_FILE"),
            manifest.clone().into_os_string()
        )]
    );
    fs::create_dir_all(&tree).expect("tree");
    assert_eq!(
        own(),
        vec![(OsString::from("RUNFILES_DIR"), tree.into_os_string())]
    );
    fs::write(&manifest, "").expect("manifest");
    assert_eq!(
        own(),
        vec![(
            OsString::from("RUNFILES_MANIFEST_FILE"),
            manifest.into_os_string()
        )]
    );
}

#[test]
fn own_if_present_runfiles_take_only_an_existing_manifest() {
    let root = temp("runfiles_if_present");
    let program = root.join("tool.bat");
    fs::create_dir_all(root.join("tool.bat.runfiles")).expect("tree");
    assert_eq!(
        launcher::runfiles_env(Runfiles::OwnIfPresent, &program),
        Vec::new()
    );
    let manifest = root.join("tool.runfiles_manifest");
    fs::write(&manifest, "").expect("manifest");
    assert_eq!(
        launcher::runfiles_env(Runfiles::OwnIfPresent, &program),
        vec![(
            OsString::from("RUNFILES_MANIFEST_FILE"),
            manifest.into_os_string()
        )]
    );
    assert_eq!(launcher::runfiles_env(Runfiles::None, &program), Vec::new());
}

#[test]
fn a_manifest_only_program_reads_its_manifest_in_every_mode_that_reads_runfiles() {
    let root = temp("runfiles_manifest_only");
    let program = root.join("tool.exe");
    let manifest = root.join("tool.exe.runfiles_manifest");
    fs::write(&manifest, "").expect("manifest");
    for mode in [Runfiles::Own, Runfiles::OwnIfPresent] {
        assert_eq!(
            launcher::runfiles_env(mode, &program),
            vec![(
                OsString::from("RUNFILES_MANIFEST_FILE"),
                manifest.clone().into_os_string()
            )],
            "{mode:?}"
        );
    }
}

#[test]
fn a_command_finds_the_libraries_it_loads_on_its_program_search_path() {
    let root = temp("dll_dirs");
    let mut only = stage(&["a.toml"], None);
    let mut check = command("env");
    check.argv = vec![fake_tool(), "env".to_owned(), "PATH".to_owned()];
    check
        .env
        .push(("PATH".to_owned(), format!("{EXECROOT}/system")));
    check.dll_dirs = vec![
        format!("{EXECROOT}/rustc/bin"),
        format!("{EXECROOT}/rustc/lib"),
    ];
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "A")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    let want = env::join_paths(
        ["rustc/bin", "rustc/lib", "system"].map(|dir| format!("{EXECROOT}/{dir}")),
    )
    .expect("join");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim_end(),
        want.to_str().expect("utf8")
    );
}
