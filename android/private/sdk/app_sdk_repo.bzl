"""Repository rule that assembles the Android SDK rules_android builds with."""

load("//core:fetch.bzl", "fetch_pinned")
load("//core:host.bzl", "host_cell")
load(":app_sdk.bzl", "app_sdk_substitutions", "newest_build_tools")
load(":replace.bzl", "replace_files")

visibility("private")

_EMPTY_TEMPLATE = Label("@rules_android//rules/android_sdk_repository:empty.template.bzl")

_TEMPLATE = Label("@rules_android//rules/android_sdk_repository:template.bzl")

def _write_build(ctx, substitutions):
    """Writes rules_android's SDK BUILD file."""
    ctx.template("BUILD.bazel", _TEMPLATE, substitutions = substitutions | {"__repository_name__": ctx.name})

def _android_app_sdk_repo_impl(ctx):
    dirs = json.decode(ctx.attr.host_dirs.get(host_cell(ctx), "{}"))
    if len(dirs) == 0:
        ctx.template("BUILD.bazel", _EMPTY_TEMPLATE)
        return ctx.repo_metadata(reproducible = True)
    if ctx.attr.license_error != "":
        fail(ctx.attr.license_error)
    for dest, fields in dirs.items():
        fetch_pinned(
            ctx,
            urls = fields[0],
            sha256 = fields[1],
            canonical_id = fields[2],
            output = dest,
            strip_prefix = fields[3],
        )
    replace_files(ctx, ctx.attr.host_replacements.get(host_cell(ctx), ""), "build-tools/%s/" % ctx.attr.substitutions["__build_tools_directory__"])
    _write_build(ctx, ctx.attr.substitutions)
    return ctx.repo_metadata(reproducible = True)

android_app_sdk_repo = repository_rule(
    implementation = _android_app_sdk_repo_impl,
    attrs = {
        "host_dirs": attr.string_dict(
            doc = "Host cell to a JSON map of directory under the SDK root to [url, sha256, canonical_id, strip_prefix].",
        ),
        "host_replacements": attr.string_dict(
            doc = "Host cell to the replacements of its build-tools, as replace_files takes them.",
        ),
        "license_error": attr.string(doc = "Failure raised when the SDK is fetched without its license accepted."),
        "substitutions": attr.string_dict(doc = "Keys rules_android's SDK BUILD template takes."),
    },
)

def _android_home_sdk_repo_impl(ctx):
    home = ctx.getenv("ANDROID_HOME", "")
    if home == "":
        fail("android: use_android_home = True needs ANDROID_HOME set to the folder of an installed Android SDK")
    sdk = ctx.path(home)
    level = "android-%d" % ctx.attr.api_level
    build_tools_dir = sdk.get_child("build-tools")
    platform = sdk.get_child("platforms", level)
    platform_tools = sdk.get_child("platform-tools")
    for directory in [build_tools_dir, platform, platform_tools]:
        ctx.watch(directory)
    installed = [entry.basename for entry in build_tools_dir.readdir()] if build_tools_dir.exists else []
    build_tools = newest_build_tools(installed, ctx.attr.minimum_build_tools)
    missing = []
    if build_tools == "":
        missing.append("build-tools;%s or newer" % ctx.attr.minimum_build_tools)
    if not platform.exists:
        missing.append("platforms;" + level)
    if not platform_tools.exists:
        missing.append("platform-tools")
    if len(missing) > 0:
        fail("android: the SDK in ANDROID_HOME, %s, lacks %s; install them with sdkmanager" % (home, ", ".join(missing)))
    for parts in [["build-tools", build_tools], ["platforms", level], ["platform-tools"]]:
        ctx.symlink(sdk.get_child(*parts), "/".join(parts))
    _write_build(ctx, app_sdk_substitutions(ctx.attr.api_level, build_tools))
    ctx.file("BUILD.bazel", ctx.read("BUILD.bazel") + """
filegroup(
    name = "android_jar",
    srcs = ["platforms/%s/android.jar"],
)
""" % level)
    return ctx.repo_metadata(reproducible = True)

android_home_sdk_repo = repository_rule(
    implementation = _android_home_sdk_repo_impl,
    attrs = {
        "api_level": attr.int(doc = "Platform API level to build with.", mandatory = True),
        "minimum_build_tools": attr.string(doc = "Oldest build-tools release to accept.", mandatory = True),
    },
    local = True,
)
