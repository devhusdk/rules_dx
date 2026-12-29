#[cfg(test)]
mod tests {
    use dx_nested::Case;
    use dx_nested::compose;
    use std::fs;
    use std::path::Path;

    const PINS: &str = "cli/prebuilt/prebuilt.json";

    const USER_PATCHES: &str = "bazel_dep(name = \"rules_cc\", version = \"0.2.31\")\ninclude(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n";

    const LLVM_PROJECT: &str = "llvm++llvm+llvm-project";

    const BUILD: &str = r#"load("@rules_cc//cc:cc_static_library.bzl", "cc_static_library")
load("@rules_cc//cc:defs.bzl", "cc_library", "cc_shared_library")
load("@rules_dx//cc:defs.bzl", "cc_binary")

cc_binary(
    name = "c_bin",
    srcs = ["main.c"],
)

cc_binary(
    name = "cc_bin",
    srcs = ["main.cc"],
)

cc_library(
    name = "greet",
    srcs = ["greet.cc"],
    hdrs = ["greet.h"],
    features = ["parse_headers"],
)

cc_shared_library(
    name = "greet_shared",
    deps = [":greet"],
)

cc_static_library(
    name = "greet_static",
    deps = [":greet"],
)
"#;

    const GREET_H: &str = "#pragma once\n\n#include <string>\n\nstd::string greet();\n";

    const GREET_CC: &str = "#include \"greet.h\"\n\nstd::string greet() { return \"hi\"; }\n";

    const TOOLS: [&str; 3] = [
        "/exec/header-parser",
        "/exec/link-wrapper",
        "/exec/static-library-validator",
    ];

    const SOURCE_ONLY: &str =
        "deps(@@llvm+//sanitizers:sanitizers_headers_include_search_directory)";

    const MAIN_C: &str =
        "#include <stdio.h>\n\nint main(void) {\n    puts(\"from c\");\n    return 0;\n}\n";

    const MAIN_CC: &str = "#include <iostream>\n#include <string>\n\nint main() {\n    std::string text = \"from c++\";\n    std::cout << text << std::endl;\n    return 0;\n}\n";

    #[test]
    fn c_and_cxx_build_with_llvm_project_missing() {
        let archive = dx_testing::must(
            fs::canonicalize(dx_testing::env_file("DX_RUNTIMES_ARCHIVE")),
            "resolve the archive",
        );
        let sha256 = dx_testing::must(dx_testing::sha256_file(&archive), "hash the archive");
        let key = dx_testing::env_text("DX_RUNTIMES_KEY");
        let platform = dx_testing::env_text("DX_RUNTIMES_PLATFORM");
        let pins = format!(
            "{{\"tools\": {{\"llvm_runtimes\": {{\"fingerprint\": {{\"{platform}\": \"{sha256}\"}}, \"inputs_sha256\": \"{key}\", \"release\": \"prebuilt-llvm_runtimes-test\", \"sha256\": {{\"{platform}\": \"{sha256}\"}}}}}}, \"urls\": [\"https://prebuilt.invalid/{{release}}/{{asset}}\"]}}\n"
        );
        let distdir = dx_test_scratch::tempdir("distdir");
        let _copied = dx_testing::must(
            fs::copy(
                &archive,
                distdir
                    .path()
                    .join(format!("dx-llvm-runtimes-{platform}.tar.zst")),
            ),
            "copy the archive into the distdir",
        );
        let distdir_flag = format!("--distdir={}", distdir.path().display());
        let rules_scratch = dx_test_scratch::tempdir("rules_dx");
        let rules = rules_scratch.path();
        let source = dx_testing::must(
            dx_testing::rules_dx_runfiles(),
            "find the rules_dx runfiles",
        );
        dx_testing::shadow_tree(&source, rules, Path::new(PINS), &pins);

        let case = Case::consumer_at("prebuilt_runtimes_consumer", rules, USER_PATCHES);
        let _include = dx_testing::must(
            compose::write_user_patches(case.root()),
            "write the rules_dx patches",
        );
        case.write("BUILD.bazel", BUILD);
        case.write("main.c", MAIN_C);
        case.write("main.cc", MAIN_CC);
        case.write("greet.h", GREET_H);
        case.write("greet.cc", GREET_CC);
        let absent = dx_test_scratch::tempdir("absent");
        let missing = absent.path().join("llvm-project");
        let override_flag = format!("--override_repository={LLVM_PROJECT}={}", missing.display());
        let bazel = |command: &str, targets: &[&str]| {
            let mut args = vec![
                command,
                "--color=no",
                "--curses=no",
                "--experimental_output_paths=off",
                &distdir_flag,
                &override_flag,
            ];
            args.extend(targets);
            case.bazel(&args)
        };
        let build = bazel("build", &["//:greet_shared", "//:greet_static"]);
        let actions = bazel("aquery", &["//:all"]);
        let targets = [("//:c_bin", "from c"), ("//:cc_bin", "from c++")];
        let runs = targets.map(|(target, _)| bazel("run", &[target]));
        let control = bazel("query", &[SOURCE_ONLY]);
        drop(case);

        assert!(build.status.success(), "build:\n{}", build.combined());
        assert!(actions.status.success(), "aquery:\n{}", actions.combined());
        for tool in TOOLS {
            assert!(
                actions.stdout.contains(tool),
                "no action runs {tool}:\n{}",
                actions.stdout
            );
        }
        for (&(target, expected), run) in targets.iter().zip(&runs) {
            let output = run.combined();
            assert!(run.status.success(), "{target}:\n{output}");
            assert!(
                run.stdout.lines().any(|line| line == expected),
                "{target} printed no {expected:?}:\n{output}"
            );
        }
        let output = control.combined();
        assert!(
            !control.status.success() && output.contains(&missing.display().to_string()),
            "{SOURCE_ONLY} did not reach the overridden {LLVM_PROJECT}:\n{output}"
        );
    }
}
