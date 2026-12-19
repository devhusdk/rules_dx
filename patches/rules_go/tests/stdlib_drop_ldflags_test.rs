#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    fn cgo(test: &str) -> PathBuf {
        let cgo =
            dx_testing::scratch_dir(test).join(format!("cgo{}", std::env::consts::EXE_SUFFIX));
        let _bytes = dx_testing::must(
            std::fs::copy(dx_testing::env_file("DX_PRINT_ARGS"), &cgo),
            "copy the stand-in for cgo",
        );
        cgo
    }

    fn passed_to_cgo(cgo: &Path, ldflags: &str, unrecorded: &str) -> String {
        let output = dx_testing::must(
            dx_testing::run(
                &dx_testing::env_file("DX_GO_BUILDER"),
                &[
                    "filterbuildid",
                    &cgo.to_string_lossy(),
                    &format!("-ldflags={ldflags}"),
                ],
                &[("GO_UNRECORDED_LDFLAGS", unrecorded)],
            ),
            "run the builder",
        );
        dx_testing::assert_success(&output);
        output
            .stdout
            .trim_end()
            .strip_prefix("-ldflags=")
            .unwrap_or_else(|| panic!("cgo got no -ldflags: {}", output.stdout))
            .to_owned()
    }

    #[test]
    fn toolchain_flags_are_dropped() {
        let cgo = cgo("dropped");
        for (ldflags, unrecorded, want) in [
            (
                r#""-Lout/lib" "-lc++" "-pthread" "-lresolv""#,
                "-Lout/lib -lc++",
                r#""-pthread" "-lresolv""#,
            ),
            (
                r#""-fsanitize=memory" "-Lout/lib" "-pthread""#,
                "-Lout/lib",
                r#""-fsanitize=memory" "-pthread""#,
            ),
            (r#""-pthread" "-lresolv""#, "", r#""-pthread" "-lresolv""#),
            (r#""-pthread""#, "-Lout/lib", r#""-pthread""#),
            (r#""-L" "out/lib" "-Lother""#, "-L out/lib", r#""-Lother""#),
            (
                r#""-pthread" "-Lout/lib" "-pthread" "-lresolv""#,
                "-pthread -Lout/lib",
                r#""-pthread" "-lresolv""#,
            ),
        ] {
            assert_eq!(
                passed_to_cgo(&cgo, ldflags, unrecorded),
                want,
                "{ldflags} without {unrecorded}"
            );
        }
    }

    #[test]
    fn flags_are_kept_when_go_would_read_past_them() {
        let cgo = cgo("kept");
        for (ldflags, unrecorded) in [
            (r#""-pthread" "-Lout/lib" "-pthread""#, "-pthread -Lout/lib"),
            (
                r#""-lpthread" "-Lout/lib" "-pthread" "-lpthread""#,
                "-lpthread -Lout/lib",
            ),
            (
                r#""-pthread" "-lresolv" "-Lout/lib" "-pthread" "-lresolv""#,
                "-pthread -lresolv -Lout/lib",
            ),
        ] {
            assert_eq!(
                passed_to_cgo(&cgo, ldflags, unrecorded),
                ldflags,
                "{ldflags} without {unrecorded}"
            );
        }
    }
}
