use crate::sign_support::Signer;
use std::fs;
use std::path::Path;

pub(crate) fn expect_failure(
    runner: &Signer,
    outputs: &[&Path],
    label: &str,
    pattern: &str,
    want: i32,
    changes: &[(&str, Option<&str>)],
) -> String {
    for output in outputs {
        let _removed = fs::remove_file(output);
    }
    let (code, log) = runner.run(changes);
    assert_eq!(
        code,
        Some(want),
        "{label} exited {code:?}, want {want}\n{log}"
    );
    assert!(log.contains(pattern), "{label} misses '{pattern}'\n{log}");
    for output in outputs {
        assert!(!output.exists(), "{label} left {} behind", output.display());
    }
    log
}
