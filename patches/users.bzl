"""Which rules_dx patches dx generate gives consumers, and the rule that embeds them in dx."""

load("//core/modules:versions.bzl", "GO_SDK_SDKS", "GO_SDK_VERSION")

visibility(["//patches/..."])

USER_MODULES = {
    "aspect_bazel_lib": "aspect_bazel_lib",
    "aspect_rules_js": "rules_js",
    "aspect_rules_ts": "aspect_rules_ts",
    "aspect_tools_telemetry": "aspect_tools_telemetry",
    "bazel_lib": "bazel_lib",
    "bazel_skylib": "bazel_skylib",
    "bazel_linux_packages": "bazel_linux_packages",
    "apple_support": "apple_support",
    "avro-cpp": "avro-cpp",
    "elfutils": "elfutils",
    "gazelle": "gazelle",
    "gcc_toolchain": "gcc_toolchain",
    "grpc": "grpc",
    "hermetic_launcher": "hermetic_launcher",
    "jq.bzl": "jq",
    "llvm": "llvm",
    "protobuf": "protobuf",
    "rules_android": "rules_android",
    "rules_apple": "rules_apple",
    "rules_cc": "rules_cc",
    "rules_dart": "rules_dart",
    "rules_flutter": "rules_flutter",
    "rules_foreign_cc": "rules_foreign_cc",
    "rules_go": "rules_go",
    "rules_java": "rules_java",
    "rules_jvm_external": "rules_jvm_external",
    "rules_kotlin": "rules_kotlin",
    "rules_m4": "rules_m4",
    "rules_nodejs": "rules_nodejs",
    "rules_oci": "rules_oci",
    "rules_perl": "rules_perl_bcr",
    "rules_py": "rules_py",
    "rules_python": "rules_python",
    "rules_rs": "rules_rs",
    "rules_shell": "rules_shell",
    "rules_swift": "rules_swift",
    "windows_support": "windows_support",
    "with_cfg.bzl": "with_cfg",
    "yq.bzl": "yq",
}

ROOT_ONLY_PATCHES = {
    "aspect_tools_telemetry": [
        "lockfile_notice_fact.patch",
    ],
    "bazel_skylib": [
        "analysis_test_own_instrumented_files.patch",
        "analysis_test_plain_transition.patch",
    ],
    "gcc_toolchain": [
        "extracted_archive.patch",
    ],
    "rules_flutter": [
        "lock_extension.patch",
    ],
    "rules_py": [
        "bazel_placeholders.patch",
        "hub_unknown_dep_group.patch",
        "no_build_package.patch",
        "pinned_pbs_index.patch",
        "toolchain_decls_once.patch",
        "unmerged_extras.patch",
    ],
    "windows_support": [
        "asan_packages.patch",
        "drop_downloads.patch",
        "dx_cc_extension.patch",
        "license_ids.patch",
        "pins.patch",
        "reproducible_extensions.patch",
    ],
}

CONSUMER_ONLY_PATCHES = {
    "rules_py": [
        "host_libc_glibc.patch",
    ],
}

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
    args.add_all(
        ["{}:{}".format(module, file) for module, files in ROOT_ONLY_PATCHES.items() for file in files],
        before_each = "--root-only",
    )
    args.add_all(
        ["{}:{}:{}".format(module, USER_MODULES[module], file) for module, files in CONSUMER_ONLY_PATCHES.items() for file in files],
        before_each = "--consumer-only",
    )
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
