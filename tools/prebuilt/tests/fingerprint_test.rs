use dx_nested_core as nested;
use dx_testing::{copy_executable, env_file, read};
use std::path::PathBuf;

const MODULE: &str = r#"module(name = "proof")

bazel_dep(name = "dep", version = "1")
local_path_override(module_name = "dep", path = "dep")

bazel_dep(name = "proof_cc", version = "1", repo_name = "rules_cc")
local_path_override(module_name = "proof_cc", path = "proof_cc")

patched = use_repo_rule("//:defs.bzl", "patched")
patched(name = "patched", patch = "//:fix.patch", source = "//:upstream.txt")

register_toolchains("//:registered")
"#;

const CC_INFO: &str = "CcInfo = provider(fields = [\"compilation_context\"])\n";

const DEFS: &str = r#"load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")

_TYPE = "//d:toolchain_type"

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
    started = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.symlink(output = started, target_file = ctx.file.launcher, is_executable = True)
    descriptor = ctx.actions.declare_file(ctx.label.name + ".launch")
    ctx.actions.write(descriptor, ctx.attr.starts)
    return [platform_common.ToolchainInfo(started = started, files = [descriptor, ctx.file.program])]

toolchain_impl = rule(
    implementation = _toolchain_impl,
    attrs = {
        "launcher": attr.label(allow_single_file = True),
        "program": attr.label(allow_single_file = True),
        "starts": attr.string(),
    },
)

def _tool_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.run(
        executable = ctx.toolchains[_TYPE].started,
        tools = ctx.toolchains[_TYPE].files,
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

def _object_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".o")
    ctx.actions.run(
        executable = ctx.toolchains[_TYPE].started,
        tools = ctx.toolchains[_TYPE].files,
        arguments = ["-isystem", "system", out.path],
        inputs = ctx.files.srcs + ctx.files.discovered,
        outputs = [out],
        mnemonic = "CppCompile",
    )
    return [
        DefaultInfo(files = depset([out])),
        CcInfo(compilation_context = struct(headers = depset(ctx.files.hdrs))),
    ]

compiled = rule(
    implementation = _object_impl,
    attrs = {
        "discovered": attr.label_list(allow_files = True),
        "hdrs": attr.label_list(allow_files = True),
        "implementation_deps": attr.label_list(),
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

const BUILD: &str = r#"load(":defs.bzl", "compiled", "mode", "program", "tool", "toolchain_impl")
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
    launcher = "//cli/launcher:exec_launcher",
    program = "program.txt",
    starts = "compile v1",
)

toolchain(
    name = "registered",
    toolchain = ":compiler",
    toolchain_type = "//d:toolchain_type",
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

compiled(
    name = "object",
    srcs = ["main.c"],
    hdrs = ["declared.h"],
    discovered = [],
    implementation_deps = [":private"],
)

compiled(
    name = "private",
    hdrs = ["private.h"],
)

fingerprint(
    name = "object_check",
    asset = "object.o",
    target = ":object",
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
            ("main.c", "main\n"),
            ("declared.h", "declared 1\n"),
            ("system/system.h", "system\n"),
            ("private.h", "private 1\n"),
            ("program.txt", "program 1\n"),
            (
                "cli/launcher/BUILD.bazel",
                "exports_files([\"exec_launcher\"])\n",
            ),
            ("cli/launcher/exec_launcher", "launcher 1\n"),
            (
                "d/BUILD.bazel",
                "toolchain_type(name = \"toolchain_type\", visibility = [\"//visibility:public\"])\n",
            ),
            (
                "proof_cc/MODULE.bazel",
                "module(name = \"proof_cc\", version = \"1\")\n",
            ),
            ("proof_cc/cc/common/BUILD.bazel", ""),
            ("proof_cc/cc/common/cc_info.bzl", CC_INFO),
            (
                "dep/MODULE.bazel",
                "module(name = \"dep\", version = \"1\")\n",
            ),
            ("dep/BUILD.bazel", "exports_files([\"lib.txt\"])\n"),
            ("dep/lib.txt", "release 1\n"),
        ] {
            case.write(path, text);
        }
        case.write("fingerprint.bzl", &read(&env_file("DX_FINGERPRINT_BZL")));
        copy_executable(&env_file("DX_FINGERPRINT_DIGEST"), &case.join("digest.bin"));
        Self {
            case,
            build: BUILD.to_owned(),
        }
    }

    fn fingerprint(&self, flags: &[&str]) -> String {
        self.fingerprint_of("check", "tool", flags)
    }

    fn fingerprint_of(&self, target: &str, asset: &str, flags: &[&str]) -> String {
        let label = format!("//:{target}");
        let args = [&["build", label.as_str()], flags].concat();
        let run = self.case.bazel(&args);
        assert!(run.status.success(), "{}", run.combined());
        let info = self.case.bazel(&[&["info", "bazel-bin"], flags].concat());
        assert!(info.status.success(), "{}", info.combined());
        read(&PathBuf::from(info.stdout.trim()).join(format!("{asset}.fingerprint")))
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
    proof
        .case
        .write("cli/launcher/exec_launcher", "launcher 2\n");
    assert_eq!(proof.fingerprint(&[]), seen[0], "the launcher");
    assert_eq!(
        proof.fingerprint(&["-c", "dbg"]),
        seen[0],
        "the caller's mode"
    );
    let changes: [Change; 8] = [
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
        ("the program the toolchain starts", &[], |edited| {
            edited.case.write("program.txt", "program 2\n");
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

#[test]
fn headers_a_compiler_discovered_do_not_change_the_fingerprint_and_declared_ones_do() {
    let mut proof = Proof::new();
    let object = |built: &Proof| built.fingerprint_of("object_check", "object.o", &[]);
    let fresh = object(&proof);
    proof.rewrite_build(
        "discovered = [],",
        "discovered = [\"declared.h\", \"private.h\", \"system/system.h\"],",
    );
    assert_eq!(object(&proof), fresh, "after header discovery");
    proof.case.write("declared.h", "declared 2\n");
    let changed = object(&proof);
    assert_ne!(changed, fresh, "a declared header");
    proof.case.write("private.h", "private 2\n");
    assert_ne!(
        object(&proof),
        changed,
        "a header of an implementation dependency"
    );
}
