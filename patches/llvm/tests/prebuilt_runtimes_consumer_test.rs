//! A consumer whose index has the runtimes archive of its platform builds C and C++ without `llvm-project`,
//! with the internal tools of the archive.

#[cfg(test)]
mod tests {
    use dx_nested::Case;
    use dx_nested::compose;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    const INDEX: &str = "cc/llvm/runtimes_prebuilt.json";

    const USER_PATCHES: &str = "bazel_dep(name = \"rules_cc\", version = \"0.2.29\")\ninclude(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n";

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

    /// The archived tools, which the consumer's actions must run instead of building them.
    const TOOLS: [&str; 3] = [
        "/exec/header-parser",
        "/exec/link-wrapper",
        "/exec/static-library-validator",
    ];

    /// A label that reaches `llvm-project` whatever the index says.
    const SOURCE_ONLY: &str =
        "deps(@@llvm+//sanitizers:sanitizers_headers_include_search_directory)";

    const MAIN_C: &str =
        "#include <stdio.h>\n\nint main(void) {\n    puts(\"from c\");\n    return 0;\n}\n";

    const MAIN_CC: &str = "#include <iostream>\n#include <string>\n\nint main() {\n    std::string text = \"from c++\";\n    std::cout << text << std::endl;\n    return 0;\n}\n";

    /// Links every entry of `from` into `to`, except the next component of `rel`, which it recurses into or writes.
    fn shadow(from: &Path, to: &Path, rel: &Path, text: &str) {
        let mut components = rel.components();
        let first = dx_testing::must(components.next().ok_or(rel), "a path component");
        let rest = components.as_path();
        let () = dx_testing::must(fs::create_dir_all(to), "create the shadow directory");
        for entry in dx_testing::must(fs::read_dir(from), "list the checkout") {
            let name = dx_testing::must(entry, "read an entry").file_name();
            let skipped = name.to_string_lossy().starts_with("bazel-") || name == ".git";
            if name != first.as_os_str() && !skipped {
                let () =
                    dx_testing::must(symlink(from.join(&name), to.join(&name)), "link an entry");
            }
        }
        if rest.as_os_str().is_empty() {
            dx_testing::write_text(&to.join(first), text);
        } else {
            shadow(&from.join(first), &to.join(first), rest, text);
        }
    }

    #[test]
    fn c_and_cxx_build_with_llvm_project_missing() {
        let archive = dx_testing::must(
            fs::canonicalize(dx_testing::env_file("DX_RUNTIMES_ARCHIVE")),
            "resolve the archive",
        );
        let sha256 = dx_testing::must(dx_testing::sha256_file(&archive), "hash the archive");
        let index = format!(
            "{{\"linux_x86_64_gnu.2.28\": {{\"url\": \"file://{}\", \"sha256\": \"{sha256}\"}}}}\n",
            archive.display()
        );
        let rules = dx_testing::scratch_dir("rules_dx");
        let source = dx_testing::must(dx_testing::rules_dx_source(), "find the checkout");
        shadow(&source, &rules, Path::new(INDEX), &index);

        let case = Case::consumer_at("prebuilt_runtimes_consumer", &rules, USER_PATCHES);
        let _include = dx_testing::must(
            compose::write_user_patches(case.root(), &[]),
            "write the rules_dx patches",
        );
        case.write("BUILD.bazel", BUILD);
        case.write("main.c", MAIN_C);
        case.write("main.cc", MAIN_CC);
        case.write("greet.h", GREET_H);
        case.write("greet.cc", GREET_CC);
        let missing = dx_testing::scratch_dir("absent").join("llvm-project");
        let override_flag = format!("--override_repository={LLVM_PROJECT}={}", missing.display());
        // A nested Bazel runs actions unsandboxed, where path-mapped actions cannot run.
        let bazel = |command: &str, target: &str| {
            case.bazel(&[
                command,
                "--color=no",
                "--curses=no",
                "--experimental_output_paths=off",
                &override_flag,
                target,
            ])
        };
        let build = bazel("build", "//:all");
        let actions = bazel("aquery", "//:all");
        let targets = [("//:c_bin", "from c"), ("//:cc_bin", "from c++")];
        let runs = targets.map(|(target, _)| bazel("run", target));
        let control = bazel("query", SOURCE_ONLY);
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
