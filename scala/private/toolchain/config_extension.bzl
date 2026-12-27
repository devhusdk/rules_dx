"""The `scala` extension: the Scala config repo and the hub of the Scala toolchain implementations."""

load("//core:hub.bzl", "render_select")
load("//core:module_tags.bzl", "only_tag")
load(":releases.bzl", "SCALA_RELEASES", "scalafix_version", "semanticdb_impl", "version_suffix")

visibility(["//scala", "//scala/tests"])

SCALA_VERSION = "2.13.18"
SCALA_VERSIONS = [SCALA_VERSION, "3.3.9"]

HUB_NAME = "dx_scala_toolchains"

_JDK_TOO_NEW = ["3.1", "3.2"]

def scala_version_error(version):
    """Returns why rules_dx cannot build with a Scala version, or None."""
    if version in SCALA_RELEASES:
        return None
    reason = ""
    if ".".join(version.split(".")[:2]) in _JDK_TOO_NEW:
        reason = ", because its compiler cannot read the class files of the JDK rules_dx uses"
    return "Scala version {} is not supported{}; the supported versions are {}".format(repr(version), reason, ", ".join(SCALA_RELEASES))

def scala_release(version):
    """Returns the supported release of a `major.minor` version, or the version itself."""
    if version.count(".") != 1:
        return version
    for release in SCALA_RELEASES:
        if release.startswith(version + "."):
            return release
    return version

def _scala_versions(tag):
    """Returns the default Scala version and every version, from the root module's `toolchain` tag or None."""
    if tag == None:
        return SCALA_VERSION, SCALA_VERSIONS
    version = scala_release(tag.scala_version)
    versions = [version]
    for extra in [scala_release(v) for v in tag.scala_versions]:
        if extra not in versions:
            versions.append(extra)
    for v in versions:
        error = scala_version_error(v)
        if error:
            fail("scala.toolchain: " + error)
    return version, versions

_CONFIG_BUILD = """load("@bazel_skylib//rules:common_settings.bzl", "string_flag")
string_flag(
    name = "scala_version",
    build_setting_default = "{version}",
    scope = "universal",
    values = {versions},
    visibility = ["//visibility:public"],
)
"""

_CONFIG_SETTING = """config_setting(
    name = "scala_version{suffix}",
    flag_values = {{":scala_version": "{version}"}},
    visibility = ["//visibility:public"],
)
"""

_CONFIG_SRCS = """
filegroup(
    name = "dx_bzl_srcs",
    srcs = ["config.bzl"],
    visibility = ["//visibility:public"],
)
"""

def _config_impl(rctx):
    version = rctx.attr.scala_version
    versions = rctx.attr.scala_versions
    major, minor = version.rsplit(".", 1)
    rctx.file("config.bzl", "\n".join([
        "SCALA_VERSION='" + version + "'",
        "SCALA_VERSIONS=" + str(versions),
        "SCALA_MAJOR_VERSION='" + major + "'",
        "SCALA_MINOR_VERSION='" + minor + "'",
        "ENABLE_COMPILER_DEPENDENCY_TRACKING=False",
    ]))
    build = _CONFIG_BUILD.format(version = version, versions = versions)
    build += "".join([_CONFIG_SETTING.format(suffix = version_suffix(v), version = v) for v in versions])
    build += _CONFIG_SRCS
    rctx.file("BUILD", build)
    return rctx.repo_metadata(reproducible = True)

_config_repository = repository_rule(
    implementation = _config_impl,
    attrs = {
        "scala_version": attr.string(mandatory = True, doc = "The default Scala version."),
        "scala_versions": attr.string_list(mandatory = True, doc = "Every Scala version the hub supports."),
    },
)

def hub_build(versions):
    """Returns the hub BUILD whose toolchain implementations, wartremover plugin and scalafix select the Scala version."""
    impls = {"semanticdb": {}, "upstream": {}, "testing": {}, "wartremover": {}, "scalafix": {}, "scalafix_hosted": {}}
    for v in versions:
        suffix = version_suffix(v)
        version_setting = str(Label("@rules_scala_config//:scala_version" + suffix))
        impls["semanticdb"][version_setting] = str(Label("//scala/private/toolchain:" + semanticdb_impl(v)))
        impls["upstream"][version_setting] = str(Label("@rules_scala_toolchains//scala:toolchain" + suffix + "_impl"))
        impls["testing"][version_setting] = str(Label("@rules_scala_toolchains//testing:testing_toolchain" + suffix + "_impl"))
        impls["wartremover"][version_setting] = str(Label("@dx_wartremover" + suffix + "//jar"))
        scalafix = "//scala/private/quality/tools:scalafix" + version_suffix(scalafix_version(v))
        impls["scalafix"][version_setting] = str(Label(scalafix))
        impls["scalafix_hosted"][version_setting] = str(Label(scalafix + "_hosted"))

    out = ['package(default_visibility = ["//visibility:public"])\n']
    for name, by_version in impls.items():
        out.append('alias(\n    name = "{}_impl",\n    actual = {},\n)\n'.format(name, render_select(by_version.items())))
    return "\n".join(out)

def _hub_impl(rctx):
    rctx.file("BUILD.bazel", hub_build(rctx.attr.scala_versions))
    return rctx.repo_metadata(reproducible = True)

_hub_repository = repository_rule(
    implementation = _hub_impl,
    doc = "Writes the hub of the Scala toolchain implementations, wartremover plugins and scalafix builds for the given Scala versions.",
    attrs = {
        "scala_versions": attr.string_list(mandatory = True, doc = "Every Scala version that gets toolchains."),
    },
)

def _scala_impl(mctx):
    version, versions = _scala_versions(only_tag(mctx.modules, "scala", "toolchain"))
    _config_repository(
        name = "rules_scala_config",
        scala_version = version,
        scala_versions = versions,
    )
    _hub_repository(
        name = HUB_NAME,
        scala_versions = versions,
    )
    return mctx.extension_metadata(reproducible = True)

_toolchain = tag_class(
    doc = "Chooses the Scala versions; only the root module's tag counts.",
    attrs = {
        "scala_version": attr.string(default = SCALA_VERSION, doc = "The default Scala version, such as `3.3.9`, or `3.3` for the supported release of that line."),
        "scala_versions": attr.string_list(doc = "More Scala versions that targets select with `scala_version`."),
    },
)

scala = module_extension(
    implementation = _scala_impl,
    doc = "Writes `@rules_scala_config` and the Scala toolchain hub.",
    tag_classes = {"toolchain": _toolchain},
)
