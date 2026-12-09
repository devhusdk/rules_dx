"""Identity tests pinning the authoritative toolchain binding."""

load("@rules_rust//rust/platform:triple_mappings.bzl", "triple_to_constraint_set")
load("@rules_rust//rust/private:repository_utils.bzl", "BUILD_for_toolchain")
load("//core/modules:versions.bzl", "RUSTFMT_VERSION", "RUST_VERSION")
load("//core/private/testing:defs.bzl", "expect_equal", "expect_false", "starlark_test")
load("//rust/private/toolchain:bindings.bzl", "CLIPPY_TOOLCHAIN_TYPE", "RUSTFMT_TOOLCHAIN_TYPE", "RUST_TOOLCHAIN_TYPE")
load("//rust/private/toolchain:hub.bzl", "crate_triples", "hub_toolchains", "is_msvc", "main_build", "msvc_build", "musl_build", "rustfmt_build", "target_triples", "triple_constraints")
load("//rust/private/toolchain:tools.bzl", "exec_prefixes", "tools_repo")

_AT = "@"

EXPECTED_IDENTITY_OBSERVATIONS = """subject //rust/tests:identity_under_test
field clippy.owner=""" + _AT + """@+dx_rust_tools+rust_linux_x86_64__x86_64-unknown-linux-gnu__stable_tools//:clippy_toolchain
field clippy.path=external/+dx_rust_tools+rust_linux_x86_64__x86_64-unknown-linux-gnu__stable_tools/clippy_toolchain/bin/clippy-driver
field rustc.owner=""" + _AT + """@+dx_rust_tools+rust_linux_x86_64__x86_64-unknown-linux-gnu__stable_tools//:rust_toolchain
field rustc.path=external/+dx_rust_tools+rust_linux_x86_64__x86_64-unknown-linux-gnu__stable_tools/rust_toolchain/bin/rustc
field rustfmt.owner=""" + _AT + """@+dx_rust_tools+rustfmt_""" + RUSTFMT_VERSION + """__x86_64-unknown-linux-gnu_tools//:bin/rustfmt
field rustfmt.path=external/+dx_rust_tools+rustfmt_""" + RUSTFMT_VERSION + """__x86_64-unknown-linux-gnu_tools/bin/rustfmt
aspect_field aspect_seen=True
aspect_field field_count=6
aspect_field has_subject=True
aspect_field subject_label=//rust/tests:identity_under_test
aspect_field transitive_count=0"""

_REAL_TYPE_PREFIX = str(Label("//rust/toolchain:rust"))[:-4]

_MUSL_FIXTURE = [struct(
    name = "musl_fixture",
    cell = "linux_x86_64",
    channel = "stable",
    exec_triple = "x86_64-unknown-linux-gnu",
    target = "x86_64-unknown-linux-musl",
)]

_LIBC_MUSL = str(Label("@llvm//constraints/libc:musl"))

def _repo_naming(toolchain):
    """Returns how the tools hub names a toolchain's repository, by where the toolchain runs and what it targets."""
    name = tools_repo(toolchain, exec_prefixes())[1]
    kind = "rwm-" if name.startswith("rwm-") else "rw-" if name.startswith("rw-") else "full"
    return "{} exec, {} target: {}".format("windows" if "windows" in toolchain.exec_triple else "other", "msvc" if is_msvc(toolchain) else "other", kind)

def _rules_rust_constraints(triple):
    """Returns the constraints rules_rust gives a triple, with the musl libc rules_dx adds and without the WASI version, as rules_dx registers one WASI triple."""
    renamed = {"@platforms//os:osx": "@platforms//os:macos"}
    libc = [_LIBC_MUSL] if triple.endswith("-musl") else []
    constraints = [c for c in triple_to_constraint_set(triple) if c != "@rules_rust//rust/platform:wasi_preview_1"]
    return sorted([str(Label(renamed.get(c, c))) for c in constraints] + libc)

_HUBS = main_build(hub_toolchains(RUST_VERSION), []) + msvc_build(hub_toolchains(RUST_VERSION), []) + musl_build(hub_toolchains(RUST_VERSION), []) + rustfmt_build()

def _declared_types(build):
    return sorted({line.split('"')[1]: True for line in build.split("\n") if line.strip().startswith("toolchain_type = ")}.keys())

_ALIAS_TYPES = {
    "@rules_rust//cargo:toolchain_type": "cargo",
    "@rules_rust//rust:toolchain": "rust",
    "@rules_rust//rust:toolchain_type": "rust",
    "@rules_rust//rust/clippy:toolchain_type": "clippy",
    "@rules_rust//rust/rust_analyzer:toolchain_type": "rust_analyzer",
    "@rules_rust//rust/rustdoc:toolchain_type": "rustdoc",
    "@rules_rust//rust/rustfmt:toolchain_type": "rustfmt",
}

def _rules_rust_declared_type(alias):
    """Returns the type `BUILD_for_toolchain` declares for `alias`, as the rules_rust repository rules call it."""
    return _declared_types(BUILD_for_toolchain(
        name = "t",
        toolchain = "//:t",
        toolchain_type = alias,
        target_settings = [],
        target_compatible_with = [],
        exec_compatible_with = [],
    ))

_LINUX_X86_64 = ["@platforms//os:linux", "@platforms//cpu:x86_64"]

def toolchain_identity_tests(name, size = "small"):
    starlark_test(
        name = name + "_binding",
        size = size,
        mode = "load",
        checks = [
            expect_equal(
                "rustc binds to the main Rust toolchain type",
                RUST_TOOLCHAIN_TYPE,
                "@rules_rust//rust:toolchain_type",
            ),
            expect_equal(
                "clippy binds to the registered clippy toolchain type",
                CLIPPY_TOOLCHAIN_TYPE,
                "@rules_rust//rust/clippy:toolchain_type",
            ),
            expect_equal(
                "rustfmt binds to the registered rustfmt toolchain type",
                RUSTFMT_TOOLCHAIN_TYPE,
                "@rules_rust//rust/rustfmt:toolchain_type",
            ),
            expect_equal(
                "the tools hub names each repository as rules_rust does: the MSVC aliases first, then the compact names of Windows exec repositories",
                sorted({_repo_naming(toolchain): True for toolchain in hub_toolchains(RUST_VERSION)}.keys()),
                ["other exec, msvc target: rwm-", "other exec, other target: full", "windows exec, msvc target: rwm-", "windows exec, other target: rw-"],
            ),
            expect_equal(
                "the hub declares each toolchain under its real type, which Bazel can filter, not an alias",
                _declared_types(musl_build(_MUSL_FIXTURE, [])) + _declared_types(rustfmt_build()),
                [_REAL_TYPE_PREFIX + t for t in ["cargo", "clippy", "rust", "rustdoc"]] + [_REAL_TYPE_PREFIX + "rustfmt"],
            ),
            expect_equal(
                "toolchains the rules_rust repository rules declare under an alias type land under its real type",
                {alias: _rules_rust_declared_type(alias) for alias in _ALIAS_TYPES},
                {alias: [_REAL_TYPE_PREFIX + real] for alias, real in _ALIAS_TYPES.items()},
            ),
            expect_equal(
                "the rules_dx hub covers every rules_dx host, their musl variants, the Android tuples, the iOS environments and the wasm triples",
                target_triples(),
                [
                    "aarch64-apple-darwin",
                    "aarch64-apple-ios",
                    "aarch64-apple-ios-sim",
                    "aarch64-linux-android",
                    "aarch64-pc-windows-msvc",
                    "aarch64-unknown-linux-gnu",
                    "aarch64-unknown-linux-musl",
                    "wasm32-unknown-unknown",
                    "wasm32-wasip1",
                    "x86_64-apple-darwin",
                    "x86_64-apple-ios",
                    "x86_64-linux-android",
                    "x86_64-pc-windows-msvc",
                    "x86_64-unknown-linux-gnu",
                    "x86_64-unknown-linux-musl",
                ],
            ),
            expect_equal(
                "the rules_dx hub runs on the rules_dx hosts only",
                sorted({t.exec_triple: True for t in hub_toolchains(RUST_VERSION)}.keys()),
                [
                    "aarch64-apple-darwin",
                    "aarch64-pc-windows-msvc",
                    "aarch64-unknown-linux-gnu",
                    "x86_64-apple-darwin",
                    "x86_64-pc-windows-msvc",
                    "x86_64-unknown-linux-gnu",
                ],
            ),
            expect_equal(
                "each triple has the constraints rules_rust gives it",
                {triple: sorted(triple_constraints(triple)) for triple in target_triples()},
                {triple: _rules_rust_constraints(triple) for triple in target_triples()},
            ),
            expect_equal(
                "the hub has one WASI triple, so its toolchains need no WASI version constraint",
                [t for t in target_triples() if str(Label("@platforms//os:wasi")) in triple_constraints(t)],
                ["wasm32-wasip1"],
            ),
            expect_false(
                "the hubs name no rules_rust target, so registering them does not fetch rules_rust",
                "@rules_rust" in _HUBS or "rules_rust+" in _HUBS,
            ),
            expect_equal(
                "crate hubs resolve for every rules_dx host, Android, iOS and wasm triple, and leave musl to the glibc settings",
                crate_triples(),
                [
                    "aarch64-apple-darwin",
                    "aarch64-apple-ios",
                    "aarch64-apple-ios-sim",
                    "aarch64-linux-android",
                    "aarch64-pc-windows-msvc",
                    "aarch64-unknown-linux-gnu",
                    "wasm32-unknown-unknown",
                    "wasm32-wasip1",
                    "x86_64-apple-darwin",
                    "x86_64-apple-ios",
                    "x86_64-linux-android",
                    "x86_64-pc-windows-msvc",
                    "x86_64-unknown-linux-gnu",
                ],
            ),
        ],
    )
    starlark_test(
        name = name,
        size = size,
        mode = "analysis",
        subjects = ["//rust/tests:identity_under_test"],
        expected_observations = EXPECTED_IDENTITY_OBSERVATIONS,
        target_compatible_with = _LINUX_X86_64,
    )
