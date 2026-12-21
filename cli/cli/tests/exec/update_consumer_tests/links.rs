use super::cargo::cargo_harness;
use super::harness::run_with;
use crate::update_live::ScriptRunner;
use std::fs;

#[cfg(unix)]
#[test]
fn consumer_check_with_a_lock_linking_outside_fails_before_launch() {
    for (argv, lock) in [
        (["update", "crates"], "consumer-rs/crates/Cargo.lock"),
        (["update", "web"], "consumer-npm/web/pnpm-lock.yaml"),
    ] {
        let harness = cargo_harness("link-out");
        let outside = harness
            .workspace
            .parent()
            .expect("parent")
            .join("outside-lock.txt");
        fs::write(&outside, b"outside\n").expect("outside");
        let at = harness.workspace.join(lock);
        fs::remove_file(&at).expect("remove lock");
        std::os::unix::fs::symlink(&outside, &at).expect("link");
        let runner = ScriptRunner::new(&[]);
        let (code, out, err) = run_with(&argv, &runner, &harness);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(err.contains("leaves the workspace"), "{err}");
        assert!(runner.launches.borrow().is_empty());
        assert_eq!(fs::read(&outside).expect("outside"), b"outside\n");
    }
}

#[cfg(unix)]
#[test]
fn consumer_check_that_writes_through_an_inside_link_is_restored() {
    let harness = cargo_harness("link-in");
    let at = harness.workspace.join("consumer-rs/crates/Cargo.lock");
    let real = harness.workspace.join("consumer-rs/crates/real.lock");
    fs::rename(&at, &real).expect("rename");
    std::os::unix::fs::symlink(&real, &at).expect("link");
    let before = fs::read(&real).expect("real");
    let runner = ScriptRunner::new(&[]);
    runner
        .writes
        .borrow_mut()
        .push((at.clone(), b"rewritten\n".to_vec()));
    let (code, out, err) = run_with(&["update", "crates"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        dx_testing::cli::stderr_diagnostics(&err),
        [
            (
                "check_wrote",
                "failed to check crates: consumer-rs/crates/Cargo.lock (restored); refresh Cargo.lock with `dx update --apply crates` instead"
            ),
            (
                "update_recovery",
                "recovery: rerun `dx update crates` for 1 not-updated set(s) (0 succeeded, 1 failed); retry is idempotent; nothing to roll back"
            )
        ],
        "{err}"
    );
    assert!(
        fs::symlink_metadata(&at)
            .expect("meta")
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read(&real).expect("real"), before);
}
