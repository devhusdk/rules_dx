"""Typed native-configuration targets for adapters."""

load("//core:wrapper.bzl", "SCHEMAS_ATTRS")
load(
    "//core/quality/private:native_config_impl.bzl",
    "native_config_error",
    _DxClangTidyProfileInfo = "DxClangTidyProfileInfo",
    _DxNativeConfigInfo = "DxNativeConfigInfo",
)
load(":sources.bzl", "config_source_class", "is_workspace_file", "quality_sources_info")

visibility(["//..."])

DxNativeConfigInfo = _DxNativeConfigInfo
DxClangTidyProfileInfo = _DxClangTidyProfileInfo

def _package(target, folders):
    path = "/".join([part for part in [target.label.package, target.label.name] if part])
    links = [f for f in target[DefaultInfo].files.to_list() if f.short_path == path]
    if not links:
        fail("native_config: %s does not link an npm package" % target.label)
    return struct(files = target[DefaultInfo].default_runfiles.files, folders = folders.split(","), link = links[0])

def _owned_config(config, label):
    """Returns the quality sources of a checked-in config in the target's own package, or none for a config that another package or no check owns."""
    class_id = config_source_class(config.extension)
    if class_id == "" or not config.is_source or not is_workspace_file(config) or config.owner.package != label.package:
        return []
    return [quality_sources_info({class_id: [config]}, str(label))]

def native_config_impl(ctx, tool_id):
    """Checks one native config target of tool_id and returns its files, DxNativeConfigInfo and the quality sources it owns."""
    config = ctx.file.src
    config_path = config.path if config else ""
    config_is_source = config.is_source if config else False
    nested = [
        struct(file = f, folders = folders.split(","))
        for target, folders in ctx.attr.nested.items()
        for f in target[DefaultInfo].files.to_list()
    ]
    data = [struct(path = f.path, is_source = f.is_source) for f in ctx.files.data + [entry.file for entry in nested]]
    err = native_config_error(tool_id, config_path, config_is_source, data, ctx.attr.allow_generated)
    if err != "":
        fail(err + " (in " + str(ctx.label) + ")")
    closure = depset([config] + ctx.files.data)
    return [
        DefaultInfo(files = closure),
        DxNativeConfigInfo(
            closure = closure,
            config = config,
            nested = nested,
            packages = [_package(target, folders) for target, folders in ctx.attr.packages.items()],
            tool_id = tool_id,
        ),
    ] + _owned_config(config, ctx.label)

NATIVE_CONFIG_ATTRS = SCHEMAS_ATTRS | {
    "allow_generated": attr.bool(
        doc = "Accepts generated config and data files, not only checked-in sources.",
        default = False,
    ),
    "data": attr.label_list(
        doc = "Extra files the tool reads alongside its config.",
        allow_files = True,
        default = [],
    ),
    "nested": attr.label_keyed_string_dict(
        doc = "Configs in folders below src and the files they name, each with the comma-separated folders whose sources need it.",
        allow_files = True,
    ),
    "packages": attr.label_keyed_string_dict(
        cfg = "exec",
        doc = "Linked npm packages that the configs import, such as `//:node_modules/eslint-plugin-foo`, each with the comma-separated folders whose sources need it, or an empty string for all.",
    ),
    "src": attr.label(
        doc = "Config file the tool reads, normally a checked-in source.",
        allow_single_file = True,
        mandatory = True,
    ),
}

def _dx_tool_config_impl(ctx):
    return native_config_impl(ctx, ctx.attr.tool)

dx_tool_config = rule(
    implementation = _dx_tool_config_impl,
    doc = "Native config file for the tool its tool attr names; that tool's tool() row sets the suffixes src may end in.",
    attrs = NATIVE_CONFIG_ATTRS | {
        "tool": attr.string(
            doc = "Tool ID the config is for, such as ruff or eslint.",
            mandatory = True,
        ),
    },
)

def _clang_tidy_profile_impl(ctx):
    return [
        DefaultInfo(files = depset([ctx.file.src])),
        DxClangTidyProfileInfo(config = ctx.file.src, disabled_checks = ctx.attr.disabled_checks),
    ]

clang_tidy_profile = rule(
    implementation = _clang_tidy_profile_impl,
    doc = "A clang-tidy config that targets list in aspect_hints to replace the shipped config.",
    attrs = {
        "disabled_checks": attr.string_list(doc = "Checks turned off on top of the config."),
        "src": attr.label(doc = "clang-tidy config file.", allow_single_file = [".clang-tidy"], mandatory = True),
    },
)
