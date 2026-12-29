#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    fn cgo(test: &str, stand_in: &str) -> PathBuf {
        let cgo =
            dx_testing::scratch_dir(test).join(format!("cgo{}", std::env::consts::EXE_SUFFIX));
        dx_testing::copy_executable(&dx_testing::env_file(stand_in), &cgo);
        cgo
    }

    fn filtered(tool: &Path, args: &[&str], env: &[(&str, &str)]) -> String {
        let tool = tool.to_string_lossy();
        let mut builder_args = vec!["filterbuildid", &*tool];
        builder_args.extend(args);
        let output = dx_testing::must(
            dx_testing::run(&dx_testing::env_file("DX_GO_BUILDER"), &builder_args, env),
            "run the builder",
        );
        dx_testing::assert_success(&output);
        output.stdout
    }

    fn passed_to_cgo(cgo: &Path, ldflags: &str) -> String {
        filtered(cgo, &[&format!("-ldflags={ldflags}")], &[])
            .trim_end()
            .strip_prefix("-ldflags=")
            .unwrap_or_else(|| panic!("cgo got no -ldflags"))
            .to_owned()
    }

    #[test]
    fn flags_that_name_an_output_directory_are_dropped() {
        let cgo = cgo("dropped", "DX_PRINT_ARGS");
        for (ldflags, want) in [
            (
                r#""-fuse-ld=lld" "-Lbazel-out/cfg/bin/lib" "-Wl,-rpath,bazel-out/cfg/bin/lib" "bazel-out/cfg/bin/libunwind.a" "-lresolv""#,
                r#""-fuse-ld=lld" "-lresolv""#,
            ),
            (
                r#""-L" "bazel-out/cfg/bin/lib" "--sysroot" "external/sysroot" "-Wl,-rpath" "-Wl,bazel-out/cfg/bin/lib" "-pthread""#,
                r#""--sysroot" "external/sysroot" "-pthread""#,
            ),
            (
                r#""-Xlinker" "-rpath" "-Xlinker" "bazel-out/cfg/bin/lib" "-Xlinker" "bazel-out/cfg/bin/a.lds" "-Xlinker" "-z" "-Xlinker" "now""#,
                r#""-Xlinker" "-z" "-Xlinker" "now""#,
            ),
            (
                r#""-pie" "bazel-out/cfg/bin/crt1.o" "-pthread""#,
                r#""-pie" "-pthread""#,
            ),
        ] {
            assert_eq!(passed_to_cgo(&cgo, ldflags), want, "{ldflags}");
        }
    }

    #[test]
    fn all_other_flags_are_kept() {
        let cgo = cgo("kept", "DX_PRINT_ARGS");
        for ldflags in [
            r#""-Wl,--push-state,-no-as-needed" "-fsanitize=address" "-Lexternal/toolchain/lib" "-pthread""#,
            r#""-pthread" "-L""#,
        ] {
            assert_eq!(passed_to_cgo(&cgo, ldflags), ldflags);
        }
    }

    #[test]
    fn flags_in_the_environment_are_dropped_for_cgo_only() {
        let ldflags = r#""-Lbazel-out/cfg/bin/lib" "-pthread""#;
        let env = [("CGO_LDFLAGS", ldflags)];
        let recorded = |output: &str| {
            output
                .lines()
                .find_map(|line| line.strip_prefix("CGO_LDFLAGS="))
                .map(str::to_owned)
        };
        let cgo = cgo("environment", "DX_PRINT_ENV");
        assert_eq!(
            recorded(&filtered(&cgo, &[], &env)).as_deref(),
            Some(r#""-pthread""#)
        );
        let print_env = dx_testing::env_file("DX_PRINT_ENV");
        assert_eq!(
            recorded(&filtered(&print_env, &[], &env)).as_deref(),
            Some(ldflags)
        );
    }
}
