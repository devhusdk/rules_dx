use std::env;
use std::path::Path;
use std::process::Command;

fn main() {
    let program = env::var_os("CARGO_BIN_EXE_greet-user").unwrap();
    assert!(Path::new(&program).is_absolute());
    let done = Command::new(program)
        .current_dir(env::temp_dir())
        .output()
        .unwrap();
    assert!(done.status.success());
    assert_eq!(
        String::from_utf8(done.stdout).unwrap(),
        "hello from the program\n"
    );
}
