#[cfg(test)]
mod tests {
    use dx_testing::{env_file, env_text, run};

    #[test]
    fn tool_reports_the_pinned_version() {
        let tool = env_file("TOOL");
        let want = env_text("WANT_VERSION");
        let out = run(&tool, &["--version"], &[]).expect("tool must execute");
        assert!(out.status.success(), "--version failed: {}", out.combined());
        assert!(
            out.stdout.contains(&want),
            "expected version {want}, got: {}",
            out.stdout
        );
    }
}
