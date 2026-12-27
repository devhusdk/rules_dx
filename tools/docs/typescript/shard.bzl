"""TypeDoc runs and DocIr shard actions shared by the TypeScript and JavaScript docs aspects."""

load("@aspect_rules_js//js:libs.bzl", "js_binary_lib", "js_lib_helpers")
load("@bazel_lib//lib:copy_to_bin.bzl", "COPY_FILE_TO_BIN_TOOLCHAINS", "copy_files_to_bin_actions")
load("//core:resources.bzl", "dx_heavy_resources")
load("//core:rlocation.bzl", "repo_relative_path")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "docs_option", "docs_package", "extract_shard_action")

visibility(["//tools/docs/components", "//tools/docs/javascript", "//tools/docs/typescript/fixture/..."])

JS_DOCS_ATTRS = DOCS_ATTRS | {
    "docs_data": attr.label_list(allow_files = True, doc = "More files the API reference reads, such as the README.md and package.json of the package, or what docs_tsconfig extends."),
    "docs_entry_points": attr.string_list(doc = "Files of the package whose exports the API reference documents; defaults to every source that is no test."),
    "docs_tsconfig": attr.label(allow_single_file = [".json"], doc = "The tsconfig the API reference reads the sources with; defaults to the one of the library."),
}

TYPEDOC_DOCS_ATTRS = JS_DOCS_ATTRS | {
    "docs_options": attr.string_list(doc = "More TypeDoc options, such as --includeVersion."),
}

TYPEDOC_TOOL_ATTRS = {
    "_ts_extract": attr.label(
        cfg = "exec",
        default = Label("@dx_prebuilt//dx:typescript_extract"),
        executable = True,
    ),
    "_typedoc": attr.label(
        cfg = "exec",
        default = Label("//javascript/private/quality/bin:typedoc"),
        executable = True,
    ),
}

JS_DOCS_TOOLCHAINS = COPY_FILE_TO_BIN_TOOLCHAINS

_TEST_MARKERS = [".test.", ".spec.", "_test."]

_TYPEDOC_JSON_SCHEMA = "2.0"

_RESERVED_OPTIONS = ["plugin", "options", "tsconfig", "entryPoints", "json", "out", "basePath", "disableGit", "sourceLinkTemplate"]

def js_docs_directory(ctx):
    """Returns the directory of the visited library under the output root, where the docs tools run."""
    return "/".join([part for part in [ctx.label.workspace_root, ctx.label.package] if part]) or "."

def js_docs_inputs(ctx, inputs):
    """Returns inputs with what docs_data and docs_tsconfig of the visited library add, all under the output root."""
    targets = getattr(ctx.rule.attr, "docs_data", None) or []
    files = list(getattr(ctx.rule.files, "docs_data", []))
    tsconfig = getattr(ctx.rule.attr, "docs_tsconfig", None)
    if tsconfig:
        targets = targets + [tsconfig]
        files.append(ctx.rule.file.docs_tsconfig)
    if not targets:
        return inputs
    return depset(copy_files_to_bin_actions(ctx, files), transitive = [inputs, js_lib_helpers.gather_files_from_js_infos(
        targets = targets,
        include_sources = True,
        include_types = False,
        include_transitive_sources = True,
        include_transitive_types = False,
        include_npm_sources = False,
    )])

def js_docs_tsconfig(ctx, found):
    """Returns docs_tsconfig of the visited library, else the only file in found, else None. A library that sets other docs options needs one of them."""
    chosen = getattr(ctx.rule.file, "docs_tsconfig", None)
    if chosen:
        return chosen
    if len(found) == 1:
        return found[0]
    for option in ["data", "entry_points", "options"]:
        if docs_option(ctx, option, None):
            fail("%s: docs_%s needs docs_tsconfig, or one tsconfig.json of the package in deps" % (ctx.label, option))
    return None

def js_docs_entry_points(ctx, srcs, extensions):
    """Returns docs_entry_points of the visited library, else its srcs with one of the extensions that are neither tests nor declarations, relative to the package."""
    chosen = docs_option(ctx, "entry_points", None)
    if chosen:
        for entry in chosen:
            if entry.rpartition(".")[2] not in extensions:
                fail("%s: docs_entry_points: %s is no .%s file" % (ctx.label, entry, ", .".join(extensions)))
        return chosen
    prefix = ctx.label.package + "/" if ctx.label.package else ""
    return sorted([
        repo_relative_path(f.short_path).removeprefix(prefix)
        for f in srcs
        if f.extension in extensions and ".d." not in f.basename and not any([marker in f.basename for marker in _TEST_MARKERS])
    ])

def _declared_path(file):
    path = file.path[len(file.root.path) + 1:] if file.root.path else file.path
    return None if "node_modules" in path.split("/") else path

def _typedoc_inputs_file(ctx, name, inputs):
    """Writes the paths under the output root of the inputs TypeDoc may see, npm packages left out."""
    file = ctx.actions.declare_file(name)
    paths = ctx.actions.args()
    paths.set_param_file_format("multiline")
    paths.add_all(inputs, map_each = _declared_path, expand_directories = False)
    ctx.actions.write(file, paths)
    return file

def _from_directory(root, file):
    return root + "/" + _declared_path(file)

def _check_options(ctx, options):
    for option in options:
        flag = option.removeprefix("--").partition("=")[0]
        if option.startswith("--") and flag in _RESERVED_OPTIONS:
            fail("%s: docs_options: %s is set by the API reference and cannot be overridden" % (ctx.label, option))

def typedoc_shard(ctx, tsconfig, entry_points, inputs):
    """Runs TypeDoc over the entry points of the visited library and returns struct(shard, groups): the DocIr shard and the output groups with TypeDoc's JSON."""
    package = docs_package(ctx)
    options = docs_option(ctx, "options", [])
    _check_options(ctx, options)
    inputs = js_docs_inputs(ctx, inputs)
    stem = "_dx_docs/" + ctx.label.name
    typedoc_json = ctx.actions.declare_file(stem + ".typedoc.json")
    inputs_file = _typedoc_inputs_file(ctx, stem + ".typedoc_inputs.txt", inputs)
    directory = js_docs_directory(ctx)
    root = "/".join([".."] * len(directory.split("/"))) if directory != "." else "."
    arguments = ctx.actions.args()
    arguments.add_all([
        _from_directory(root, inputs_file),
        root,
        "--tsconfig",
        _from_directory(root, tsconfig),
        "--name",
        package,
        "--basePath",
        ".",
        "--json",
        _from_directory(root, typedoc_json),
        "--disableGit",
        "--sourceLinkTemplate",
        "{path}",
        "--excludePrivate",
        "--excludeProtected",
        "--excludeInternal",
        "--excludeExternals",
        "--treatWarningsAsErrors",
        "--treatValidationWarningsAsErrors",
    ])
    arguments.add_all(entry_points, before_each = "--entryPoints")
    arguments.add_all(options)
    js_binary_lib.run_binary_action(
        ctx,
        mnemonic = "DxTypedoc",
        progress_message = "TypeDoc JSON of %{label}",
        executable = ctx.attr._typedoc[DefaultInfo].files_to_run,
        inputs = depset([inputs_file], transitive = [inputs]),
        outputs = [typedoc_json],
        arguments = [arguments],
        env = {"JS_BINARY__CHDIR": directory},
        resource_set = dx_heavy_resources,
    )
    prefix = ctx.label.package + "/" if ctx.label.package else ""
    config = ";".join([
        "tsconfig=" + repo_relative_path(tsconfig.short_path),
        "entry=" + ",".join([prefix + entry for entry in entry_points]),
        "typedoc-json=" + _TYPEDOC_JSON_SCHEMA,
        "options=" + " ".join(options),
    ])
    shard = extract_shard_action(ctx, ctx.executable._ts_extract, stem, "typescript_extract", "TypeScript", [
        ("--typedoc", typedoc_json),
        ("--package", package),
        ("--source-prefix", ctx.label.package),
        ("--config", config),
    ], [typedoc_json])
    return struct(shard = shard, groups = {"typedoc_json": depset([typedoc_json])})

def _typedoc_inputs_impl(ctx):
    inputs = depset(ctx.files.srcs, transitive = [js_lib_helpers.gather_files_from_js_infos(
        targets = ctx.attr.srcs,
        include_sources = True,
        include_types = False,
        include_transitive_sources = True,
        include_transitive_types = False,
        include_npm_sources = False,
    )])
    return [DefaultInfo(files = depset([_typedoc_inputs_file(ctx, ctx.label.name + ".txt", inputs)]))]

typedoc_inputs = rule(
    doc = "Lists the files that a TypeDoc run may see.",
    implementation = _typedoc_inputs_impl,
    attrs = {"srcs": attr.label_list(allow_files = True, doc = "The declared inputs.")},
)
