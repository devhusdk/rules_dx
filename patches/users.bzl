"""Which rules_dx patches dx generate gives consumers, and the rule that embeds them in dx."""

load("//core/modules:versions.bzl", "GO_SDK_SDKS", "GO_SDK_VERSION")
load(":overrides.bzl", "OVERRIDES")

visibility(["//patches/..."])

ROOT_ONLY_PATCHES = [
    "aspect_tools_telemetry/lockfile_notice_fact.patch",
    "bazel_skylib/analysis_test_own_instrumented_files.patch",
    "bazel_skylib/analysis_test_plain_transition.patch",
    "gcc_toolchain/extracted_archive.patch",
    "rules_flutter/lock_extension.patch",
    "windows_support/asan_packages.patch",
    "windows_support/drop_downloads.patch",
    "windows_support/dx_cc_extension.patch",
    "windows_support/license_ids.patch",
    "windows_support/pins.patch",
    "windows_support/reproducible_extensions.patch",
]

_APPLIED = [patch for override in OVERRIDES for patch in override["patches"]]

USER_PATCHES = [
    "//patches/{}:patches".format(package)
    for package in sorted({patch.rpartition("/")[0]: None for patch in _APPLIED})
]

def _user_patches_rs_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".rs")
    for patch in ROOT_ONLY_PATCHES:
        if patch not in _APPLIED:
            fail("ROOT_ONLY_PATCHES lists {}, which patches/overrides.bzl does not list".format(patch))
    srcs = {"/".join(src.short_path.split("/")[-2:]): src for src in ctx.files.srcs}
    copies = []
    rows = []
    for module in OVERRIDES:
        patches = []
        for patch in module["patches"]:
            if patch in ROOT_ONLY_PATCHES:
                continue
            if patch not in srcs:
                fail("patches/overrides.bzl names {}, which does not exist; run `bazel run //patches:update_generated`".format(patch))
            path = "{}/{}".format(ctx.label.name, patch)
            copy = ctx.actions.declare_file(path)
            ctx.actions.symlink(output = copy, target_file = srcs[patch])
            copies.append(copy)
            patches.append("Patch {{ file: {}, text: include_str!({}) }}".format(json.encode(srcs[patch].basename), json.encode(path)))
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
    doc = "Writes the patches dx generate gives consumers as a Rust source with the patch files next to it.",
    attrs = {
        "srcs": attr.label_list(
            allow_files = [".patch"],
            default = USER_PATCHES,
        ),
    },
)
