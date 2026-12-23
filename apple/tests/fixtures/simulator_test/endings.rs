use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;
use std::thread::sleep;
use std::time::Duration;

#[test]
fn passes() {
    println!("passing");
}

#[test]
fn fails() {
    panic!("failing");
}

#[test]
fn aborts() {
    eprintln!("aborting");
    process::abort();
}

#[test]
fn hangs() {
    let path = PathBuf::from(env::var("DX_PID_FILE").expect("DX_PID_FILE is set"));
    let part = path.with_extension("part");
    fs::write(&part, process::id().to_string()).expect("write the pid");
    fs::rename(&part, &path).expect("publish the pid");
    sleep(Duration::from_secs(90));
}
