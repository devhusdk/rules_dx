"""Which rules_dx patches dx generate gives consumers, and the rule that embeds them in dx."""

load("//core/modules:versions.bzl", "GO_SDK_SDKS", "GO_SDK_VERSION")
load(":shipped.bzl", "SHIPPED")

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
        "build_toolchains_dep_group.patch",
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

def _user_patches_data_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".bzl")
    args = ctx.actions.args()
    args.add("--module", ctx.file.module)
    args.add("--out", out)
    args.add_all(USER_MODULES.keys(), before_each = "--user")
    args.add_all(
        ["{}:{}".format(module, file) for module, files in ROOT_ONLY_PATCHES.items() for file in files],
        before_each = "--root-only",
    )
    args.add_all(
        ["{}:{}:{}".format(module, USER_MODULES[module], file) for module, files in CONSUMER_ONLY_PATCHES.items() for file in files],
        before_each = "--consumer-only",
    )
    ctx.actions.run(
        executable = ctx.executable._users,
        arguments = [args],
        inputs = [ctx.file.module],
        outputs = [out],
        mnemonic = "UserPatchesData",
    )
    return [DefaultInfo(files = depset([out]))]

user_patches_data = rule(
    implementation = _user_patches_data_impl,
    doc = "Reads MODULE.bazel and writes the patches dx generate gives consumers as the SHIPPED list of a .bzl.",
    attrs = {
        "module": attr.label(allow_single_file = True, default = "//:MODULE.bazel"),
        "_users": attr.label(default = ":users", executable = True, cfg = "exec"),
    },
)

def _user_patches_rs_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".rs")
    srcs = {}
    for target in ctx.attr.srcs:
        for src in target[DefaultInfo].files.to_list():
            srcs[(src.short_path.split("/")[-2], src.basename)] = src
    copies = []
    rows = []
    for module in SHIPPED:
        patches = []
        for label in module["patches"]:
            package, _, file = label.rpartition("/")
            src = srcs.get((package, file))
            if src == None:
                fail("patches/shipped.bzl names //patches/{}:{}, which no USER_MODULES package has; run `bazel run //patches:update_generated`".format(package, file))
            path = "{}/{}/{}".format(ctx.label.name, package, file)
            copy = ctx.actions.declare_file(path)
            ctx.actions.symlink(output = copy, target_file = src)
            copies.append(copy)
            patches.append("Patch {{ file: {}, text: include_str!({}) }}".format(json.encode(file), json.encode(path)))
        rows.append("Module {{ name: {}, opt_in: {}, patch_strip: {}, patches: &[{}], version: {} }}".format(
            json.encode(module["name"]),
            "true" if module.get("opt_in", False) else "false",
            module.get("patch_strip", 0),
            ", ".join(patches),
            json.encode(module["version"]),
        ))
    sdks = [
        "({}, {}, {})".format(json.encode(platform), json.encode(archive), json.encode(sha))
        for platform, (archive, sha) in sorted(GO_SDK_SDKS.items())
    ]
    ctx.actions.write(out, "\n".join([
        "pub const MODULES: &[Module] = &[{}];".format(", ".join(rows)),
        "",
        "pub const GO_SDK_VERSION: &str = {};".format(json.encode(GO_SDK_VERSION)),
        "",
        "pub const GO_SDKS: &[(&str, &str, &str)] = &[{}];".format(", ".join(sdks)),
        "",
        "#[derive(Clone, Copy, Debug)]",
        "pub struct Patch {",
        "    pub file: &'static str,",
        "    pub text: &'static str,",
        "}",
        "",
        "#[derive(Clone, Copy, Debug)]",
        "pub struct Module {",
        "    pub name: &'static str,",
        "    pub opt_in: bool,",
        "    pub patch_strip: u32,",
        "    pub patches: &'static [Patch],",
        "    pub version: &'static str,",
        "}",
        "",
    ]))
    return [
        DefaultInfo(files = depset([out])),
        OutputGroupInfo(patches = depset(copies)),
    ]

user_patches_rs = rule(
    implementation = _user_patches_rs_impl,
    doc = "Writes the patches in patches/shipped.bzl as a Rust source with the patch files next to it.",
    attrs = {
        "srcs": attr.label_list(
            allow_files = [".patch"],
            default = ["//patches/{}:patches".format(package) for package in USER_MODULES.values()],
        ),
    },
)
