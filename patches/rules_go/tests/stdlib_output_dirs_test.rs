#[cfg(test)]
mod tests {
    fn build(test: &str, cc_env: &[&str], cc_files: &[&str]) -> dx_testing::Run {
        let sdk = dx_testing::scratch_dir(test).join("sdk");
        for dir in ["bin", "src/fmt", "src/unlisted", "pkg/tool", "pkg/include"] {
            let () = dx_testing::must(
                std::fs::create_dir_all(sdk.join(dir)),
                "create the stand-in for the SDK",
            );
        }
        for source in ["src/fmt/a.go", "src/unlisted/a.go"] {
            let () = dx_testing::must(std::fs::write(sdk.join(source), ""), "write a source");
        }
        dx_testing::copy_executable(
            &dx_testing::env_file("DX_PRINT_ENV"),
            &sdk.join(format!("bin/go{}", std::env::consts::EXE_SUFFIX)),
        );
        let packages = dx_testing::scratch_dir(test).join("packages.txt");
        let () = dx_testing::must(std::fs::write(&packages, "fmt\n"), "write the package list");
        let packages = packages.to_string_lossy();
        let sdk = sdk.to_string_lossy();
        let out = dx_testing::scratch_dir(test).join("out");
        let out = out.to_string_lossy();
        let mut args = vec![
            "stdlib",
            "-sdk",
            &sdk,
            "-goroot",
            &sdk,
            "-out",
            &out,
            "-package",
            "std",
            "-package_list",
            &packages,
        ];
        for value in cc_env {
            args.extend(["-cc_env", value]);
        }
        for file in cc_files {
            args.extend(["-cc_file", file]);
        }
        dx_testing::must(
            dx_testing::run(
                &dx_testing::env_file("DX_GO_BUILDER"),
                &args,
                &[("CGO_ENABLED", "1"), ("CC", "clang")],
            ),
            "run the builder",
        )
    }

    #[test]
    fn placeholder_becomes_the_directory_that_has_the_path() {
        let run = build(
            "one",
            &[
                "CGO_LDFLAGS=-L__GO_BAZEL_OUTPUT_DIR__/bin/libs -B__GO_BAZEL_OUTPUT_DIR__/bin/crt/x86 --sysroot=__GO_BAZEL_OUTPUT_DIR__/bin/exact -Lexternal/libs",
            ],
            &[
                "bazel-out/target/bin/libs/libc.so",
                "bazel-out/target/bin/libs/libm.so",
                "bazel-out/exec/bin/libs2/libc.so",
                "bazel-out/exec/bin/crt",
                "bazel-out/other/bin/exact",
            ],
        );
        dx_testing::assert_success(&run);
        let ldflags = run
            .stderr
            .lines()
            .find_map(|line| line.strip_prefix("CGO_LDFLAGS="))
            .unwrap_or_else(|| panic!("go got no CGO_LDFLAGS"))
            .replace("__GO_BAZEL_CC_PLACEHOLDER__", "");
        assert!(
            ldflags.starts_with("-Lbazel-out/target/bin/libs -Bbazel-out/exec/bin/crt/x86 --sysroot=bazel-out/other/bin/exact -Lexternal/libs"),
            "{ldflags}"
        );
    }

    #[test]
    fn go_command_sees_only_the_listed_packages() {
        dx_testing::assert_success(&build("listed", &[], &[]));
        let src = dx_testing::scratch_dir("listed").join("out/src");
        assert!(src.join("fmt/a.go").exists(), "fmt is gone");
        assert!(!src.join("unlisted/a.go").exists(), "unlisted is left");
    }

    #[test]
    fn path_in_no_output_directory_fails() {
        let run = build(
            "none",
            &["CGO_LDFLAGS=-L__GO_BAZEL_OUTPUT_DIR__/bin/libs"],
            &["bazel-out/target/bin/libs2/libc.so"],
        );
        dx_testing::assert_exit_code(&run, 1);
        assert!(
            run.stderr
                .contains("CGO_LDFLAGS: no file of the C toolchain is at bin/libs"),
            "{}",
            run.stderr
        );
    }

    #[test]
    fn path_in_two_output_directories_fails() {
        let run = build(
            "two",
            &["CGO_LDFLAGS=-L__GO_BAZEL_OUTPUT_DIR__/bin/libs"],
            &[
                "bazel-out/target/bin/libs/libc.so",
                "bazel-out/exec/bin/libs/libm.so",
            ],
        );
        dx_testing::assert_exit_code(&run, 1);
        assert!(
            run.stderr
                .contains("CGO_LDFLAGS: bin/libs is in both bazel-out/target and bazel-out/exec"),
            "{}",
            run.stderr
        );
    }
}
