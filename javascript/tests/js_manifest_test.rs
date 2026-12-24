use dx_testing::{env_rlocation, path_text, run_command, write_at};
use std::path::Path;
use std::process::Command;
use std::{env, fs};

fn add_entries(dir: &Path, prefix: &str, manifest: &mut String) {
    for entry in fs::read_dir(dir).expect("runfiles directory") {
        let path = entry.expect("runfile").path();
        let name = path_text(Path::new(path.file_name().expect("name")));
        let key = format!("{prefix}{name}");
        let package = key.contains("/node_modules/") && path.join("package.json").is_file();
        if path.is_dir() && !path.is_symlink() && !package {
            add_entries(&path, &format!("{key}/"), manifest);
            continue;
        }
        let target = path_text(&fs::read_link(&path).unwrap_or(path)).replace('\\', "/");
        let line = if key.contains(' ') {
            format!(" {} {target}\n", key.replace(' ', "\\s"))
        } else {
            format!("{key} {target}\n")
        };
        manifest.push_str(&line);
    }
}

fn run_without_a_tree(program: &str, args: &[&str]) -> String {
    let mut entries = String::new();
    let tree = env::var("TEST_SRCDIR").expect("TEST_SRCDIR");
    add_entries(Path::new(&tree), "", &mut entries);
    let scratch = dx_test_scratch::tempdir("js-manifest-");
    let manifest = write_at(scratch.path(), "tool.runfiles_manifest", entries);
    let run = run_command(
        Command::new(env_rlocation(program))
            .args(args)
            .env_remove("RUNFILES_DIR")
            .env_remove("TEST_SRCDIR")
            .env("RUNFILES_MANIFEST_FILE", manifest),
    )
    .expect("launcher starts");
    assert!(run.status.success(), "{}", run.combined());
    scratch.close().expect("cleanup");
    run.stdout
}

#[test]
fn a_program_in_a_package_directory_runs_from_the_manifest() {
    let version = run_without_a_tree("DX_JS_PACKAGE_PROGRAM", &["--version"]);
    assert!(version.starts_with("Version "), "{version}");
}

#[test]
fn an_escaped_manifest_key_names_the_entry_point() {
    assert_eq!(
        run_without_a_tree("DX_JS_SPACED_PROGRAM", &["one two"]),
        "one two\n"
    );
}
