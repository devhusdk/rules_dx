#[cfg(test)]
mod tests {
    const CC_PLACEHOLDER: &str = "__GO_BAZEL_CC_PLACEHOLDER__";

    fn build(test: &str, cc_env: &[&str], output_dir_files: &[&str]) -> dx_testing::Run {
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
        for file in output_dir_files {
            args.extend(["-output_dir_file", file]);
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

    fn passed_to_go<'run>(run: &'run dx_testing::Run, name: &str) -> &'run str {
        run.stderr
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .unwrap_or_else(|| panic!("go got no {name}"))
    }

    #[test]
    fn each_placeholder_becomes_the_output_directory_of_its_file() {
        let run = build(
            "one",
            &[
                "CGO_LDFLAGS=-L__GO_BAZEL_OUTPUT_DIR_0__/bin/libs --sysroot=__GO_BAZEL_OUTPUT_DIR_1__/bin/sysroot -Lbazel-out/unread/bin -Lexternal/libs",
                "CC_FLAGS=-I__GO_BAZEL_OUTPUT_DIR_1__/bin/a=b",
            ],
            &["bazel-out/target/bin/pkg", "bazel-out/exec/bin/sysroot"],
        );
        dx_testing::assert_success(&run);
        let variable = |name: &str| passed_to_go(&run, name).replace(CC_PLACEHOLDER, "");
        let ldflags = variable("CGO_LDFLAGS");
        assert!(
            ldflags.contains("-Lbazel-out/target/bin/libs --sysroot=bazel-out/exec/bin/sysroot -Lbazel-out/unread/bin -Lexternal/libs"),
            "{ldflags}"
        );
        assert_eq!(variable("CC_FLAGS"), "-Ibazel-out/exec/bin/a=b");
    }

    #[test]
    fn linker_flags_are_allowed_in_the_form_go_gets_them() {
        let run = build("allowed", &["CGO_LDFLAGS=--sysroot=external/sysroot"], &[]);
        dx_testing::assert_success(&run);
        let sysroot = format!("--sysroot={CC_PLACEHOLDER}external/sysroot");
        let ldflags = passed_to_go(&run, "CGO_LDFLAGS");
        assert!(ldflags.split(' ').any(|flag| flag == sysroot), "{ldflags}");
        let allowed = passed_to_go(&run, "CGO_LDFLAGS_ALLOW");
        assert!(allowed.split('|').any(|flag| flag == sysroot), "{allowed}");
    }

    #[test]
    fn go_command_sees_only_the_listed_packages() {
        dx_testing::assert_success(&build("listed", &[], &[]));
        let src = dx_testing::scratch_dir("listed").join("out/src");
        assert!(src.join("fmt/a.go").exists(), "fmt is gone");
        assert!(!src.join("unlisted/a.go").exists(), "unlisted is left");
    }

    #[test]
    fn file_outside_the_output_directories_fails() {
        let run = build("outside", &[], &["libc.so"]);
        dx_testing::assert_exit_code(&run, 1);
        assert!(
            run.stderr
                .contains("-output_dir_file libc.so is not in an output directory"),
            "{}",
            run.stderr
        );
    }
}
