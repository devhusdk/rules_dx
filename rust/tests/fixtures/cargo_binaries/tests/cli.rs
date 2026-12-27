use std::env;
use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

fn output(program: impl AsRef<OsStr>, dir: &Path) -> String {
    let done = Command::new(program).current_dir(dir).output().unwrap();
    assert!(done.status.success());
    String::from_utf8(done.stdout).unwrap()
}

#[test]
fn the_path_at_compile_time_runs_from_the_folder_of_the_test() {
    let dir = env::current_dir().unwrap();
    assert_eq!(
        output(env!("CARGO_BIN_EXE_greet-user"), &dir),
        "hello from the program\n"
    );
}

#[test]
fn the_path_at_run_time_runs_from_any_folder() {
    let program = env::var_os("CARGO_BIN_EXE_greet-user").unwrap();
    assert!(Path::new(&program).is_absolute());
    assert_eq!(
        output(program, &env::temp_dir()),
        "hello from the program\n"
    );
}
