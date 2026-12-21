"""OpenAPI client generation: TypeScript (Redocly generate-client)."""

load("@rules_py//py:defs.bzl", "PyInfo")
load("@rules_py//py/private:transitions.bzl", "reset_python_flags_transition")
load("//core:resources.bzl", "dx_check_resources", "dx_heavy_resources")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/codegen:codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_library_providers")
load("//core/testing:providers.bzl", "display_label")
load(":defs.bzl", "ApiSpecInfo")

visibility(["//api_spec"])

OPENAPI_TYPESCRIPT_FLAGS = [
    "--output-mode=single",
    "--runtime=inline",
    "--import-ext=js",
    "--generator=typescript",
    "--args-style=grouped",
    "--error-mode=throw",
    "--date-type=string",
]

_ENV = {
    "DO_NOT_TRACK": "1",
    "JS_BINARY__NO_CD_BINDIR": "1",
    "REDOCLY_SUPPRESS_UPDATE_NOTICE": "true",
    "REDOCLY_TELEMETRY": "off",
}

def _root(ctx, info, rule):
    label = display_label(ctx.label)
    if ctx.file.root:
        for candidate in info.roots:
            if candidate.path == ctx.file.root.path:
                return candidate
        fail(rule + " " + label + ": root " + display_label(ctx.attr.root.label) + " is not a root of " + display_label(ctx.attr.spec.label))
    if len(info.roots) != 1:
        fail(rule + " " + label + ": " + display_label(ctx.attr.spec.label) + " has " + str(len(info.roots)) + " roots; set root")
    return info.roots[0]

def _doc_arg(f):
    return f.short_path + "=" + f.path

def _preflight(ctx, info, root):
    stamp = ctx.actions.declare_file(ctx.label.name + ".preflight")
    args = ctx.actions.args()
    args.add("api_spec_preflight")
    args.add("--root", root.short_path)
    args.add("--stamp", stamp)
    args.add_all(info.files, map_each = _doc_arg, before_each = "--doc")
    ctx.actions.run(
        executable = ctx.executable._preflight,
        inputs = info.files,
        outputs = [stamp],
        arguments = [args],
        mnemonic = "OpenapiPreflight",
        resource_set = dx_check_resources,
        toolchain = None,
        progress_message = "Checking " + root.short_path + " for code generation",
    )
    return stamp

def _client_providers(ctx, out, language, runfiles = None):
    return [
        DefaultInfo(files = depset([out]), runfiles = runfiles),
        dx_quality_sources([], [], str(ctx.label)),
    ] + codegen_library_providers(ctx, "openapi", language, out, getattr(ctx.attr, "package", ""))

def _client_impl(ctx):
    info = ctx.attr.spec[ApiSpecInfo]
    root = _root(ctx, info, "api_spec_typescript_client")
    out = ctx.actions.declare_file(ctx.attr.out if ctx.attr.out else ctx.label.name + ".ts")
    raw = ctx.actions.declare_file(ctx.label.name + ".redocly.ts")
    stamp = _preflight(ctx, info, root)
    ctx.actions.run(
        executable = ctx.executable._redocly,
        inputs = depset([stamp, ctx.file._config], transitive = [info.files]),
        outputs = [raw],
        arguments = ["generate-client", root.path, "--output=" + raw.path, "--config=" + ctx.file._config.path] + OPENAPI_TYPESCRIPT_FLAGS,
        env = _ENV,
        execution_requirements = {"block-network": "1"},
        mnemonic = "OpenapiTypescriptClient",
        toolchain = None,
        resource_set = dx_heavy_resources,
        progress_message = "redocly generate-client " + root.short_path,
    )
    ctx.actions.run(
        executable = ctx.executable._isolate,
        inputs = [raw],
        outputs = [out],
        arguments = [raw.path, out.path],
        env = _ENV,
        mnemonic = "OpenapiTypescriptIsolate",
        toolchain = None,
        progress_message = "Annotating " + out.short_path + " for isolatedDeclarations",
    )
    return _client_providers(ctx, out, "typescript")

api_spec_typescript_client = rule(
    implementation = _client_impl,
    doc = "Generates one self-contained TypeScript client from an OpenAPI root of an api_spec_library.",
    attrs = {
        "out": attr.string(doc = "Output file name; defaults to NAME.ts."),
        "root": attr.label(allow_single_file = [".yaml", ".yml", ".json"], doc = "The root document; required when the spec has more than one."),
        "spec": attr.label(providers = [ApiSpecInfo], mandatory = True, doc = "The api_spec_library to generate from."),
        "_config": attr.label(default = Label("//api_spec/private/codegen:redocly.yaml"), allow_single_file = True),
        "_isolate": attr.label(default = Label("//javascript/private/quality/bin:openapi_ts_client"), executable = True, cfg = "exec"),
        "_preflight": attr.label(default = Label("@dx_prebuilt//dx:api_spec_preflight"), executable = True, cfg = "exec"),
        "_redocly": attr.label(default = Label("//javascript/private/quality/bin:redocly"), executable = True, cfg = "exec"),
    } | CODEGEN_LIBRARY_ATTRS,
)

def _go_client_impl(ctx):
    info = ctx.attr.spec[ApiSpecInfo]
    root = _root(ctx, info, "api_spec_go_client")
    out = ctx.actions.declare_file(ctx.attr.out if ctx.attr.out else ctx.label.name + ".go")
    stamp = _preflight(ctx, info, root)
    sdk = ctx.toolchains["@rules_go//go:toolchain"].sdk
    ctx.actions.run(
        executable = ctx.executable._driver,
        tools = [ctx.executable._oapi_codegen],
        inputs = depset([stamp, sdk.go], transitive = [info.files, sdk.srcs, sdk.libs, sdk.tools, sdk.headers]),
        outputs = [out],
        env = {"GOFLAGS": "-mod=mod", "GOPROXY": "off"},
        arguments = ["oapi_codegen", sdk.go.path, ctx.executable._oapi_codegen.path, out.path, "-package", ctx.attr.package, "-generate", "types,client", root.path],
        execution_requirements = {"block-network": "1"},
        mnemonic = "OpenapiGoClient",
        toolchain = "@rules_go//go:toolchain",
        progress_message = "oapi-codegen " + root.short_path,
    )
    return _client_providers(ctx, out, "go")

api_spec_go_client = rule(
    implementation = _go_client_impl,
    doc = "Generates one Go client file (types and client) with oapi-codegen from an OpenAPI root of an api_spec_library.",
    attrs = {
        "out": attr.string(doc = "Output file name; defaults to NAME.go."),
        "package": attr.string(doc = "Go package name of the generated file.", mandatory = True),
        "root": attr.label(allow_single_file = [".yaml", ".yml", ".json"], doc = "The root document; required when the spec has more than one."),
        "spec": attr.label(providers = [ApiSpecInfo], mandatory = True, doc = "The api_spec_library to generate from."),
        "_driver": attr.label(default = Label("@dx_prebuilt//dx:oapi_codegen"), executable = True, cfg = "exec"),
        "_oapi_codegen": attr.label(default = Label("@dx_prebuilt//:oapi_codegen"), executable = True, cfg = "exec"),
        "_preflight": attr.label(default = Label("@dx_prebuilt//dx:api_spec_preflight"), executable = True, cfg = "exec"),
    } | CODEGEN_LIBRARY_ATTRS,
    toolchains = ["@rules_go//go:toolchain"],
)

def _python_client_impl(ctx):
    info = ctx.attr.spec[ApiSpecInfo]
    root = _root(ctx, info, "api_spec_python_client")
    out = ctx.actions.declare_directory(ctx.attr.out if ctx.attr.out else ctx.label.name)
    stamp = _preflight(ctx, info, root)
    ctx.actions.run(
        executable = ctx.executable._generator,
        inputs = depset([stamp, ctx.file._config], transitive = [info.files]),
        outputs = [out],
        arguments = [
            "generate",
            "--path=" + root.path,
            "--output-path=" + out.path,
            "--config=" + ctx.file._config.path,
            "--meta=none",
            "--overwrite",
        ],
        env = {"HOME": "/nonexistent"},
        execution_requirements = {"block-network": "1"},
        mnemonic = "OpenapiPythonClient",
        toolchain = None,
        progress_message = "openapi-python-client " + root.short_path,
    )
    rlocation = rlocation_path(ctx, out)
    return [PyInfo(
        transitive_sources = depset([out]),
        transitive_pyi_files = depset(),
        imports = depset([rlocation.rpartition("/")[0]]),
        pyi_imports = depset(),
        virtual_dependencies = depset(),
        virtual_resolutions = depset(),
    )] + _client_providers(ctx, out, "python", ctx.runfiles(files = [out]))

api_spec_python_client = rule(
    implementation = _python_client_impl,
    cfg = reset_python_flags_transition,
    doc = "Generates one Python client package directory with openapi-python-client from an OpenAPI root of an api_spec_library; usable as a Python dep.",
    attrs = {
        "out": attr.string(doc = "Output directory name; defaults to NAME."),
        "root": attr.label(allow_single_file = [".yaml", ".yml", ".json"], doc = "The root document; required when the spec has more than one."),
        "spec": attr.label(providers = [ApiSpecInfo], mandatory = True, doc = "The api_spec_library to generate from."),
        "_config": attr.label(default = Label("//api_spec/private/codegen:openapi_python_client.yaml"), allow_single_file = True),
        "_generator": attr.label(default = Label("//core/quality/tools/python:openapi_python_client"), executable = True, cfg = "exec"),
        "_preflight": attr.label(default = Label("@dx_prebuilt//dx:api_spec_preflight"), executable = True, cfg = "exec"),
    } | CODEGEN_LIBRARY_ATTRS,
)

def _rust_client_impl(ctx):
    info = ctx.attr.spec[ApiSpecInfo]
    root = _root(ctx, info, "api_spec_rust_client")
    out = ctx.actions.declare_file(ctx.attr.out if ctx.attr.out else ctx.label.name + ".rs")
    stamp = _preflight(ctx, info, root)
    ctx.actions.run(
        executable = ctx.executable._generator,
        inputs = depset([stamp], transitive = [info.files]),
        outputs = [out],
        arguments = [root.path, out.path],
        execution_requirements = {"block-network": "1"},
        mnemonic = "OpenapiRustClient",
        toolchain = None,
        progress_message = "progenitor " + root.short_path,
    )
    return _client_providers(ctx, out, "rust")

api_spec_rust_client = rule(
    implementation = _rust_client_impl,
    doc = "Generates one Rust client file with progenitor from an OpenAPI root of an api_spec_library. The file needs progenitor-client, reqwest, serde and serde_json at compile time.",
    attrs = {
        "out": attr.string(doc = "Output file name; defaults to NAME.rs."),
        "root": attr.label(allow_single_file = [".yaml", ".yml", ".json"], doc = "The root document; required when the spec has more than one."),
        "spec": attr.label(providers = [ApiSpecInfo], mandatory = True, doc = "The api_spec_library to generate from."),
        "_generator": attr.label(default = Label("//rust/private/quality/tools:progenitor_tool"), executable = True, cfg = "exec"),
        "_preflight": attr.label(default = Label("@dx_prebuilt//dx:api_spec_preflight"), executable = True, cfg = "exec"),
    } | CODEGEN_LIBRARY_ATTRS,
)
