//! The compiler fixtures name the selected compiler and the rejected source fails with its message.

#[cfg(test)]
mod tests {
    use dx_testing::resolve_runfiles;
    use std::env;
    use std::fs;

    fn env_value(name: &str) -> String {
        env::var(name).unwrap_or_else(|_| panic!("{name} is set"))
    }

    fn plain(text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(start) = rest.find("\x1b[") {
            out.push_str(rest.get(..start).expect("string slice within bounds"));
            let tail = rest
                .get(start.saturating_add(2)..)
                .expect("string slice within bounds");
            let end = tail.find('m').map_or(tail.len(), |at| at.saturating_add(1));
            rest = tail.get(end..).expect("string slice within bounds");
        }
        out.push_str(rest);
        out
    }

    #[test]
    fn executables_name_the_selected_compiler() {
        let want = env_value("DX_PRODUCER");
        let mut executables = 0_u32;
        for rel in env_value("DX_ARTIFACTS").split_whitespace() {
            let path = resolve_runfiles(rel);
            let bytes = fs::read(&path).unwrap_or_else(|error| panic!("read {path:?}: {error}"));
            let found = dx_binfmt::producers(&bytes);
            let stem = rel.strip_suffix(".exe").unwrap_or(rel);
            if stem.ends_with("_bin") || stem.ends_with("_test") {
                executables = executables.saturating_add(1);
                assert!(!found.is_empty(), "{rel} names no producer");
            }
            assert!(
                found.is_empty() || found.contains(&want),
                "{rel} was not built by {want:?}; its producers are {found:?}"
            );
        }
        assert_eq!(
            executables, 2_u32,
            "the starter binary and the starter test are listed"
        );
    }

    #[test]
    fn rejected_source_fails_with_the_compiler_message() {
        let want = env_value("DX_REJECTED");
        let log = plain(&dx_testing::read_text(&resolve_runfiles(&env_value(
            "DX_REJECTED_LOG",
        ))));
        let (first, output) = log.split_once('\n').expect("the log has an exit line");
        let code: i32 = first
            .strip_prefix("exit: ")
            .and_then(|code| code.parse().ok())
            .unwrap_or_else(|| panic!("exit line {first:?}"));
        assert_ne!(code, 0_i32, "the compile succeeded:\n{output}");
        assert!(output.contains(&want), "want {want:?} in:\n{output}");
    }
}
