use dx_nested_core as nested;
use dx_testing::{copy_executable, env_file, read};
use std::path::PathBuf;

const MODULE: &str = r#"module(name = "proof")

bazel_dep(name = "dep", version = "1")
local_path_override(module_name = "dep", path = "dep")

bazel_dep(name = "rules_haskell", version = "1")
local_path_override(module_name = "rules_haskell", path = "rules_haskell")

bazel_dep(name = "rules_rust", version = "1")
local_path_override(module_name = "rules_rust", path = "rules_rust")

patched = use_repo_rule("//:defs.bzl", "patched")
patched(name = "patched", patch = "//:fix.patch", source = "//:upstream.txt")

register_toolchains("//:registered")
"#;

const DEFS: &str = r#"_TYPE = "@rules_rust//rust:toolchain_type"

def _patched_impl(rctx):
    rctx.file("source.txt", rctx.read(rctx.attr.source))
    rctx.patch(rctx.attr.patch)
    rctx.file("BUILD.bazel", "exports_files([\"source.txt\"])\n")

patched = repository_rule(
    implementation = _patched_impl,
    attrs = {"patch": attr.label(), "source": attr.label()},
)

ModeInfo = provider(fields = ["value"])

mode = rule(
    implementation = lambda ctx: [ModeInfo(value = ctx.build_setting_value)],
    build_setting = config.string(flag = True),
)

def _toolchain_impl(ctx):
    wrapper = ctx.actions.declare_file(ctx.label.name + ".sh")
    ctx.actions.write(wrapper, ctx.attr.script, is_executable = True)
    return [platform_common.ToolchainInfo(wrapper = wrapper)]

toolchain_impl = rule(implementation = _toolchain_impl, attrs = {"script": attr.string()})

def _tool_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.run(
        executable = ctx.toolchains[_TYPE].wrapper,
        arguments = [ctx.attr.mode[ModeInfo].value, out.path],
        inputs = ctx.files.srcs,
        outputs = [out],
    )
    return [DefaultInfo(
        files = depset([out]),
        runfiles = ctx.runfiles(root_symlinks = {ctx.attr.place: ctx.files.srcs[0]}),
    )]

tool = rule(
    implementation = _tool_impl,
    attrs = {
        "mode": attr.label(),
        "place": attr.string(default = "data/a"),
        "srcs": attr.label_list(allow_files = True),
    },
    toolchains = [_TYPE],
)

def _program_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".bin")
    ctx.actions.symlink(output = out, target_file = ctx.file.src, is_executable = True)
    return [DefaultInfo(executable = out)]

program = rule(
    implementation = _program_impl,
    attrs = {"src": attr.label(allow_single_file = True)},
    executable = True,
)
"#;

const BUILD: &str = r#"load(":defs.bzl", "mode", "program", "tool", "toolchain_impl")
load(":fingerprint.bzl", "fingerprint")

program(
    name = "fingerprint_digest",
    src = "digest.bin",
)

mode(
    name = "mode",
    build_setting_default = "plain",
)

toolchain_impl(
    name = "compiler",
    script = "compile v1",
)

toolchain(
    name = "registered",
    toolchain = ":compiler",
    toolchain_type = "@rules_rust//rust:toolchain_type",
)

tool(
    name = "tool",
    srcs = [
        "main.txt",
        "@dep//:lib.txt",
        "@patched//:source.txt",
    ],
    mode = ":mode",
)

fingerprint(
    name = "check",
    asset = "tool",
    target = ":tool",
)
"#;

const PATCH: &str = "--- source.txt\n+++ source.txt\n@@ -1 +1 @@\n-upstream\n+fixed\n";

type Change = (&'static str, &'static [&'static str], fn(&mut Proof));

struct Proof {
    case: nested::Case,
    build: String,
}

impl Proof {
    fn new() -> Self {
        let case = nested::case("fingerprint");
        for (path, text) in [
            ("MODULE.bazel", MODULE),
            ("BUILD.bazel", BUILD),
            ("defs.bzl", DEFS),
            ("fix.patch", PATCH),
            ("upstream.txt", "upstream\n"),
            ("main.txt", "main\n"),
            ("unrelated.txt", "unrelated\n"),
            (
                "dep/MODULE.bazel",
                "module(name = \"dep\", version = \"1\")\n",
            ),
            ("dep/BUILD.bazel", "exports_files([\"lib.txt\"])\n"),
            ("dep/lib.txt", "release 1\n"),
        ] {
            case.write(path, text);
        }
        for (module, package, name) in [
            ("rules_haskell", "haskell", "toolchain"),
            ("rules_rust", "rust", "toolchain_type"),
        ] {
            case.write(
                format!("{module}/MODULE.bazel"),
                &format!("module(name = \"{module}\", version = \"1\")\n"),
            );
            case.write(
                format!("{module}/{package}/BUILD.bazel"),
                &format!(
                    "toolchain_type(name = \"{name}\", visibility = [\"//visibility:public\"])\n"
                ),
            );
        }
        case.write("fingerprint.bzl", &read(&env_file("DX_FINGERPRINT_BZL")));
        copy_executable(&env_file("DX_FINGERPRINT_DIGEST"), &case.join("digest.bin"));
        Self {
            case,
            build: BUILD.to_owned(),
        }
    }

    fn fingerprint(&self, flags: &[&str]) -> String {
        let args = [&["build", "//:check"], flags].concat();
        let run = self.case.bazel(&args);
        assert!(run.status.success(), "{}", run.combined());
        let info = self.case.bazel(&[&["info", "bazel-bin"], flags].concat());
        assert!(info.status.success(), "{}", info.combined());
        read(&PathBuf::from(info.stdout.trim()).join("tool.fingerprint"))
    }

    fn rewrite_build(&mut self, from: &str, to: &str) {
        assert!(self.build.contains(from), "{from}");
        self.build = self.build.replace(from, to);
        self.case.write("BUILD.bazel", &self.build);
    }
}

#[test]
fn changing_any_input_of_the_build_changes_the_fingerprint() {
    let mut proof = Proof::new();
    let mut seen = vec![proof.fingerprint(&[])];
    proof.case.write("unrelated.txt", "changed\n");
    assert_eq!(proof.fingerprint(&[]), seen[0], "an unrelated file");
    assert_eq!(
        proof.fingerprint(&["-c", "dbg"]),
        seen[0],
        "the caller's mode"
    );
    let changes: [Change; 7] = [
        ("a source file", &[], |edited| {
            edited.case.write("main.txt", "changed\n");
        }),
        ("a patch", &[], |edited| {
            edited
                .case
                .write("fix.patch", &PATCH.replace("+fixed", "+refixed"));
        }),
        ("a flag of the build", &[], |edited| {
            edited.rewrite_build("\"plain\"", "\"static\"");
        }),
        ("a generated file of the toolchain", &[], |edited| {
            edited.rewrite_build("compile v1", "compile v2");
        }),
        ("a dependency version", &[], |edited| {
            edited.case.write("dep/lib.txt", "release 2\n");
        }),
        ("a runfiles path", &[], |edited| {
            edited.rewrite_build(
                "mode = \":mode\",",
                "mode = \":mode\",\n    place = \"data/b\",",
            );
        }),
        ("an environment flag", &["--action_env=PROOF=1"], |_| {}),
    ];
    for (input, flags, change) in changes {
        change(&mut proof);
        let now = proof.fingerprint(flags);
        assert!(
            !seen.contains(&now),
            "{input} left the fingerprint as it was"
        );
        seen.push(now);
    }
}
