//! Checks that a malformed entry prints the usage text and the expected exit code.

#[cfg(test)]
mod tests {
    use dx_testing::{env_rlocation, env_text, run};

    #[test]
    fn malformed_entry_prints_usage() {
        let want: i32 = env_text("WANT_EXIT").parse().expect("numeric exit code");
        let run = run(&env_rlocation("LEDGER"), &["tea=abc"], &[]).expect("run ledger");
        let out = run.combined();
        assert_eq!(run.status.code(), Some(want), "exit code: {out}");
        let entry = out
            .find("bad entry 'tea=abc'")
            .unwrap_or_else(|| panic!("missing bad entry message: {out}"));
        assert!(
            out[entry..].contains("Usage: ledger"),
            "missing usage text: {out}"
        );
    }
}
