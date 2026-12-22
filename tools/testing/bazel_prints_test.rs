#[cfg(test)]
mod tests {
    use dx_nested as nested;

    const WARNING: &str = "WARNING: dx_prints: module 'dep' sets dx_prints.tag(...), which only the root module may set";

    const TRACE: &str = "dx_prints trace";

    fn prints(stderr: &str) -> Vec<&str> {
        stderr
            .lines()
            .filter_map(|line| line.strip_prefix("DEBUG: ")?.split_once(": "))
            .map(|(_, message)| message)
            .collect()
    }

    #[test]
    fn a_piped_dx_build_shows_print_warnings_once_and_drops_other_prints() {
        let case = nested::case("prints");
        case.write("MODULE.bazel", "module(name = \"prints\")\n");
        case.write(
            "defs.bzl",
            &format!("print(\"{WARNING}\")\nprint(\"{TRACE}\")\nNAME = \"a\"\n"),
        );
        case.write(
            "BUILD.bazel",
            "load(\":defs.bzl\", \"NAME\")\n\nfilegroup(name = NAME, srcs = [\"a.txt\"])\n",
        );
        case.write("a.txt", "a\n");
        case.write(
            ".bazelrc",
            "build:dx_build_dev --compilation_mode=fastbuild\n",
        );
        let root = case.root().display().to_string();

        let run = case.run(
            &dx_testing::dx_binary(),
            &["build", "--workspace", &root, "--output=json", "//:a"],
            &[],
        );
        let output = run.combined();
        assert!(run.status.success(), "{output}");
        assert_eq!(prints(&run.stderr), [WARNING], "{output}");
        assert!(!run.stdout.contains(TRACE), "{output}");
    }

    #[test]
    fn a_piped_dx_generate_shows_a_module_extension_warning_once() {
        let case = nested::case("extension_prints");
        case.write(
            "MODULE.bazel",
            "module(name = \"rules_dx\")\n\ndx_prints = use_extension(\"//dx:extensions.bzl\", \"dx_prints\")\nuse_repo(dx_prints, \"dx_prints_hub\")\n",
        );
        case.write("BUILD.bazel", "");
        case.write(
            ".bazelrc",
            "build:dx_build_dev --compilation_mode=fastbuild\n",
        );
        case.write(
            "dx/extensions.bzl",
            &format!(
                "def _hub(rctx):\n    rctx.file(\"BUILD.bazel\")\n    rctx.file(\"defs.bzl\", \"NAME = 'generate'\\n\")\n\nhub = repository_rule(implementation = _hub)\n\ndef _dx_prints(mctx):\n    print(\"{WARNING}\")\n    print(\"{TRACE}\")\n    hub(name = \"dx_prints_hub\")\n\ndx_prints = module_extension(implementation = _dx_prints)\n"
            ),
        );
        let (script, text) = if cfg!(windows) {
            ("generate.bat", "@exit /b 0\\r\\n")
        } else {
            ("generate.sh", "#!/bin/sh\\nexit 0\\n")
        };
        case.write(
            "dx/defs.bzl",
            &format!(
                "def _generate(ctx):\n    out = ctx.actions.declare_file(ctx.label.name + \"/{script}\")\n    ctx.actions.write(out, \"{text}\", is_executable = True)\n    return [DefaultInfo(executable = out)]\n\ngenerate = rule(implementation = _generate, executable = True)\n"
            ),
        );
        case.write(
            "dx/BUILD.bazel",
            "load(\"@dx_prints_hub//:defs.bzl\", \"NAME\")\nload(\":defs.bzl\", \"generate\")\n\ngenerate(name = NAME, visibility = [\"//visibility:public\"])\n",
        );
        let root = case.root().display().to_string();

        let run = case.run(
            &dx_testing::dx_binary(),
            &["generate", "--apply", "--workspace", &root, "--output=json"],
            &[],
        );
        let output = run.combined();
        assert!(run.status.success(), "{output}");
        assert_eq!(prints(&run.stderr), [WARNING], "{output}");
        assert!(!run.stdout.contains(TRACE), "{output}");
    }
}
