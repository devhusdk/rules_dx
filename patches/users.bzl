"""Which rules_dx patches dx generate gives consumers, and the rule that embeds them in dx."""

load("//core/modules:versions.bzl", "GO_SDK_SDKS", "GO_SDK_VERSION")

visibility(["//patches/...", "//tools/testing/nested"])

USER_MODULES = {
    "aspect_bazel_lib": "aspect_bazel_lib",
    "aspect_rules_js": "rules_js",
    "apple_support": "apple_support",
    "avro-cpp": "avro-cpp",
    "gcc_toolchain": "gcc_toolchain",
    "llvm": "llvm",
    "rules_android": "rules_android",
    "rules_apple": "rules_apple",
    "rules_dart": "rules_dart",
    "rules_flutter": "rules_flutter",
    "rules_foreign_cc": "rules_foreign_cc",
    "rules_go": "rules_go",
    "rules_java": "rules_java",
    "rules_kotlin": "rules_kotlin",
    "rules_oci": "rules_oci",
    "rules_py": "rules_py",
    "rules_python": "rules_python",
    "rules_rust": "rules_rust",
    "rules_rust_wasm_bindgen": "rules_rust_wasm_bindgen",
    "rules_swift": "rules_swift",
    "tar.bzl": "tar.bzl",
    "windows_support": "windows_support",
}

OPT_IN_MODULES = [
    "avro-cpp",
    "gcc_toolchain",
]

ROOT_ONLY_MODULES = [
    "elfutils",
    "grpc",
]

ROOT_ONLY_PATCHES = [
    "apple_support/toolchains_gate.patch",
    "llvm/runtime_dx_settings_reset.patch",
    "rules_java/toolchains_gate.patch",
    "rules_rust_wasm_bindgen/ring_clang_cl_aarch64_windows.patch",
]

def _user_patches_rs_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".rs")
    copies = []
    for target in ctx.attr.srcs:
        for src in target[DefaultInfo].files.to_list():
            package = src.short_path.split("/")[-2]
            copy = ctx.actions.declare_file("{}/{}/{}".format(ctx.label.name, package, src.basename))
            ctx.actions.symlink(output = copy, target_file = src)
            copies.append(copy)
    args = ctx.actions.args()
    args.add("--module", ctx.file.module)
    args.add("--out", out)
    args.add("--copies", ctx.label.name)
    args.add_all(USER_MODULES.keys(), before_each = "--user")
    args.add_all(OPT_IN_MODULES, before_each = "--opt-in")
    args.add_all(ROOT_ONLY_MODULES, before_each = "--root-only-module")
    args.add_all(ROOT_ONLY_PATCHES, before_each = "--root-only-patch")
    args.add("--go-version", GO_SDK_VERSION)
    args.add_all(
        ["{},{},{}".format(platform, archive, sha) for platform, (archive, sha) in sorted(GO_SDK_SDKS.items())],
        before_each = "--go-sdk",
    )
    ctx.actions.run(
        executable = ctx.executable._users,
        arguments = [args],
        inputs = [ctx.file.module],
        outputs = [out],
        mnemonic = "UserPatchesRs",
    )
    return [
        DefaultInfo(files = depset([out])),
        OutputGroupInfo(patches = depset(copies)),
    ]

user_patches_rs = rule(
    implementation = _user_patches_rs_impl,
    doc = "Writes the consumer patches as a Rust source with the patch files next to it.",
    attrs = {
        "module": attr.label(allow_single_file = True, default = "//:MODULE.bazel"),
        "srcs": attr.label_list(
            allow_files = [".patch"],
            default = ["//patches/{}:patches".format(package) for package in USER_MODULES.values()],
        ),
        "_users": attr.label(default = ":users", executable = True, cfg = "exec"),
    },
)
