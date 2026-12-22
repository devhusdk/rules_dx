#[cfg(test)]
mod tests {
    use dx_testing::{env_rlocation, run};

    const USAGE_EXIT: i32 = if cfg!(windows) { 160 } else { 64 };

    #[test]
    fn malformed_entry_prints_usage() {
        let run = run(&env_rlocation("LEDGER"), &["tea=abc"], &[]).expect("run ledger");
        let out = run.combined();
        assert_eq!(run.status.code(), Some(USAGE_EXIT), "exit code: {out}");
        let entry = out
            .find("bad entry 'tea=abc'")
            .unwrap_or_else(|| panic!("missing bad entry message: {out}"));
        assert!(
            out[entry..].contains("Usage: ledger"),
            "missing usage text: {out}"
        );
    }
}
