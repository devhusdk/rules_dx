"""Rules that stage the runtimes of an archive and of the source side by side."""

load("@bazel_skylib//rules/directory:providers.bzl", "DirectoryInfo")
load("@llvm//prebuilt/runtimes:layout.bzl", "prebuilt_runtimes_entries")

visibility("private")

_TAR_TOOLCHAIN_TYPE = "@tar.bzl//tar/toolchain:type"

_CRT_FEATURES = ["dynamic_link_msvcrt", "static_link_msvcrt"]

def _from_source_impl(settings, attr):
    inherited = [
        feature
        for feature in settings["//command_line_option:features"]
        if feature.removeprefix("-") not in _CRT_FEATURES
    ]
    return {
        "//command_line_option:compilation_mode": attr.compilation_mode,
        "//command_line_option:features": inherited + attr.crt_features,
        "//command_line_option:force_pic": attr.force_pic,
        "//command_line_option:platforms": str(attr.platform),
        "@llvm//runtimes:prefer_prebuilt": False,
    }

_from_source = transition(
    implementation = _from_source_impl,
    inputs = ["//command_line_option:features"],
    outputs = [
        "//command_line_option:compilation_mode",
        "//command_line_option:features",
        "//command_line_option:force_pic",
        "//command_line_option:platforms",
        "@llvm//runtimes:prefer_prebuilt",
    ],
)

def _source_tree_impl(ctx):
    tree = ctx.actions.declare_directory(ctx.label.name)
    args = ctx.actions.args()
    args.add(tree.path)
    inputs = []
    for target, path in ctx.attr.files.items():
        if DirectoryInfo in target:
            directory = target[DirectoryInfo]
            inputs.append(directory.transitive_files)
            for file in directory.transitive_files.to_list():
                args.add_all([file.path, path + file.path.removeprefix(directory.path)])
        else:
            file = target[DefaultInfo].files_to_run.executable or target[DefaultInfo].files.to_list()[0]
            inputs.append(depset([file]))
            args.add_all([file.path, path])

    ctx.actions.run_shell(
        inputs = depset(transitive = inputs),
        outputs = [tree],
        arguments = [args],
        command = """\
set -eu
tree=$1
shift
while [ $# -gt 0 ]; do
    mkdir -p "$tree/$(dirname "$2")"
    cp -RL "$1" "$tree/$2"
    shift 2
done
""",
        mnemonic = "StageSourceRuntimes",
        toolchain = None,
    )
    return [DefaultInfo(files = depset([tree]))]

_source_tree = rule(
    implementation = _source_tree_impl,
    doc = "Copies each runtime built from source in a configuration to its path in a directory.",
    attrs = {
        "compilation_mode": attr.string(mandatory = True),
        "crt_features": attr.string_list(),
        "files": attr.label_keyed_string_dict(cfg = _from_source, allow_files = True, mandatory = True),
        "force_pic": attr.bool(mandatory = True),
        "platform": attr.label(mandatory = True),
    },
)

def _archive_tree_impl(ctx):
    tree = ctx.actions.declare_directory(ctx.label.name)
    bsdtar = ctx.toolchains[_TAR_TOOLCHAIN_TYPE].tarinfo.binary
    archive = ctx.file.archive
    ctx.actions.run_shell(
        inputs = [archive],
        outputs = [tree],
        tools = [bsdtar],
        arguments = [bsdtar.path, archive.path, tree.path],
        command = "set -eu; mkdir -p \"$3\"; \"$1\" -xf \"$2\" -C \"$3\"",
        mnemonic = "ExtractPrebuiltRuntimes",
        toolchain = _TAR_TOOLCHAIN_TYPE,
    )
    return [DefaultInfo(files = depset([tree]))]

_archive_tree = rule(
    implementation = _archive_tree_impl,
    doc = "Extracts a runtimes archive into a directory.",
    attrs = {"archive": attr.label(allow_single_file = [".tar.zst"], mandatory = True)},
    toolchains = [_TAR_TOOLCHAIN_TYPE],
)

def prebuilt_runtimes_parity(name, platform, compilation_mode = "opt", force_pic = True, **kwargs):
    """Declares `[name]_archive` and `[name]_source`, the runtimes of an archive and built from source apart from it."""
    _archive_tree(
        name = name + "_archive",
        archive = "@llvm//prebuilt/runtimes:" + platform,
        **kwargs,
    )
    _source_tree(
        name = name + "_source",
        compilation_mode = compilation_mode,
        crt_features = ["-dynamic_link_msvcrt", "static_link_msvcrt"] if platform.endswith("_static_crt") else [],
        files = {entry.source: entry.path for entry in prebuilt_runtimes_entries(platform)},
        force_pic = force_pic,
        platform = "@llvm//platforms:" + platform.removesuffix("_static_crt"),
        **kwargs,
    )
