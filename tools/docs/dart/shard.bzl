"""Dart API reference shards built with the pinned `dart doc`."""

load("//core:resources.bzl", "dx_dart_doc_resources")
load("//tools/docs/ir:shard.bzl", "extract_shard_action", "scratch_path")

visibility("private")

DART_TOOLCHAIN = "@rules_dart//dart:exec_tools_toolchain_type"

def _package_row(pkg):
    return pkg.package_name + "\t" + pkg.package_root

def _source_row(file):
    return file.path + "\t" + file.short_path

def dart_shard_action(ctx, info, package, stem, doc_tool, extract_tool):
    """Runs `dart doc` from the pinned Dart SDK and the extractor for one library."""
    sdk = ctx.toolchains[DART_TOOLCHAIN].dart_sdk_info
    own = info.packages[0].package_name
    packages = ctx.actions.declare_file(stem + ".packages.txt")
    rows = ctx.actions.args()
    rows.set_param_file_format("multiline")
    rows.add_all(info.transitive_packages, map_each = _package_row)
    rows.add_all(info.packages, map_each = _package_row)
    ctx.actions.write(packages, rows)
    srcs = ctx.actions.declare_file(stem + ".srcs.txt")
    files = ctx.actions.args()
    files.set_param_file_format("multiline")
    files.add_all(info.transitive_srcs, map_each = _source_row)
    ctx.actions.write(srcs, files)
    html = ctx.actions.declare_directory(stem + ".html")
    args = ctx.actions.args()
    args.add("dart_doc")
    args.add("--dart", sdk.dart)
    args.add("--packages", packages)
    args.add("--srcs", srcs)
    args.add("--own", own)
    args.add("--label", str(ctx.label))
    args.add("--scratch", scratch_path(html, stem, ".home"))
    args.add("--html", html.path)
    ctx.actions.run(
        executable = doc_tool,
        arguments = [args],
        inputs = depset([packages, srcs], transitive = [info.transitive_srcs]),
        tools = sdk.files.all,
        outputs = [html],
        mnemonic = "DxDocsDartDoc",
        resource_set = dx_dart_doc_resources,
        toolchain = DART_TOOLCHAIN,
        progress_message = "Running dart doc for %{label}",
        use_default_shell_env = False,
        env = {
            "DART_SUPPRESS_ANALYTICS": "true",
        },
    )
    shard = extract_shard_action(ctx, extract_tool, stem, "dart_extract", "Dart", [("--index", html.path + "/index.json"), ("--package", package)], [html])
    return struct(shard = shard, html = html)
