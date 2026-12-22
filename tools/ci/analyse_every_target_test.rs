#[cfg(test)]
mod tests {
    use dx_nested_core as nested;
    use dx_testing::Run;
    use std::env;

    const WORKSPACE: [(&str, &str); 6] = [
        ("MODULE.bazel", "module(name = \"rules_dx\")\n"),
        (
            "config/BUILD.bazel",
            r#"load(":flag.bzl", "flag")

flag(
    name = "clippy_output_diagnostics",
    build_setting_default = False,
)

flag(
    name = "cross_tests",
    build_setting_default = False,
)

flag(
    name = "rustc_output_diagnostics",
    build_setting_default = False,
)
"#,
        ),
        (
            "config/flag.bzl",
            r#"def _flag_impl(_ctx):
    return []

flag = rule(
    implementation = _flag_impl,
    build_setting = config.bool(flag = True),
)
"#,
        ),
        (
            "defs/BUILD.bazel",
            r#"load(":private.bzl", "write")

write(
    name = "hidden",
    visibility = ["//visibility:private"],
)

write(
    name = "shown",
    visibility = ["//visibility:public"],
)
"#,
        ),
        (
            "defs/private.bzl",
            r#"visibility("private")

def _write_impl(ctx):
    if ctx.attr.refused:
        fail("refused by the rule")
    out = ctx.actions.declare_file(ctx.attr.out or ctx.label.name)
    ctx.actions.write(out, str(ctx.label))
    return [DefaultInfo(files = depset([out]))]

write = rule(
    implementation = _write_impl,
    attrs = {
        "deps": attr.label_list(),
        "out": attr.string(),
        "refused": attr.bool(),
    },
)
"#,
        ),
        (
            "defs/public.bzl",
            "load(\":private.bzl\", _write = \"write\")\n\nwrite = _write\n",
        ),
    ];

    const HEALTHY: &str = r#"load("//defs:public.bzl", "write")

write(
    name = "changed",
    deps = ["//defs:shown"],
)
"#;

    struct Breakage {
        build: &'static str,
        reported: &'static str,
        what: &'static str,
    }

    const BREAKAGES: [Breakage; 8] = [
        Breakage {
            build: r#"load("//defs:gone.bzl", "write")

write(name = "changed")
"#,
            reported: "//defs:gone.bzl",
            what: "a load of a missing file",
        },
        Breakage {
            build: r#"load("//defs:public.bzl", "gone")

gone(name = "changed")
"#,
            reported: "'gone'",
            what: "a load of a symbol the file does not have",
        },
        Breakage {
            build: r#"load("//defs:private.bzl", "write")

write(name = "changed")
"#,
            reported: "//defs:private.bzl is not visible for loading from package //changed",
            what: "a load the .bzl file does not allow",
        },
        Breakage {
            build: r#"load("//defs:public.bzl", "write")

write(
    name = "changed",
    deps = ["//defs:hidden"],
)
"#,
            reported: "//defs:hidden",
            what: "a dependency on a target that is not visible",
        },
        Breakage {
            build: r#"load("//defs:public.bzl", "write")

write(
    name = "changed",
    deps = ["//gone:target"],
)
"#,
            reported: "no such package 'gone'",
            what: "a label in a missing package",
        },
        Breakage {
            build: r#"load("//defs:public.bzl", "write")

write(
    name = "changed",
    deps = ["//defs:gone"],
)
"#,
            reported: "//defs:gone",
            what: "a label of a missing target",
        },
        Breakage {
            build: r#"load("//defs:public.bzl", "write")

write(
    name = "changed",
    refused = True,
)
"#,
            reported: "refused by the rule",
            what: "a rule that fails in analysis",
        },
        Breakage {
            build: r#"load("//defs:public.bzl", "write")

write(
    name = "changed",
    out = "same.txt",
)

write(
    name = "other",
    out = "same.txt",
)
"#,
            reported: "changed/same.txt",
            what: "two targets that write one file",
        },
    ];

    fn analyse(case: &nested::Case, build: &str, config: &str) -> Run {
        case.write("changed/BUILD.bazel", build);
        let path = env::var("PATH").unwrap_or_default();
        let mut command = case.command(
            &dx_testing::env_file("DX_CHECK_SCRIPT"),
            &[("PATH", &path), ("BAZEL_CONFIG", config)],
        );
        let _configured = command.current_dir(case.root()).arg("analyse");
        nested::capture(command, "check.sh analyse")
    }

    #[test]
    fn the_analysis_fails_on_each_breakage_and_passes_without_one() {
        let case = nested::case("analyse_every_target");
        for (path, text) in WORKSPACE {
            case.write(path, text);
        }
        let locked = analyse(&case, HEALTHY, "--lockfile_mode=update");
        assert!(locked.status.success(), "{}", locked.combined());
        for Breakage {
            build,
            reported,
            what,
        } in BREAKAGES
        {
            let run = analyse(&case, build, "");
            let output = run.combined();
            assert!(!run.status.success(), "{what} passes:\n{output}");
            assert!(output.contains(reported), "{what}:\n{output}");
        }
        let healthy = analyse(&case, HEALTHY, "");
        assert!(healthy.status.success(), "{}", healthy.combined());
    }
}
