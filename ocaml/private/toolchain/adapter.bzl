"""The OCaml toolchain adapter and profile rules the OCaml rules read their options from."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc:find_cc_toolchain.bzl", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")

visibility("public")

_COMPILE_OPTS = ["-keep-locs", "-short-paths", "-strict-formats", "-strict-sequence"]

_DROPPED_LINK_OPTS = ["-lc++", "-fobjc-link-runtime", "-headerpad_max_install_names", "-lm"]

_MODE_OPTS = {
    "dbg": struct(link = "-O0", compile = ["-opaque", "-g", "-bin-annot"], native = []),
    "fastbuild": struct(link = "-O0", compile = ["-opaque", "-bin-annot"], native = ["-linscan"]),
    "opt": struct(link = "-Ofast", compile = ["-noassert"], native = ["-O3"]),
}

def _compilation_mode(enabled):
    if enabled("opt"):
        return "opt"
    if enabled("dbg"):
        return "dbg"
    return "fastbuild"

def _mode_options(mode, target, cc_link_line):
    opts = _MODE_OPTS[mode]
    return struct(
        compile_opts = _COMPILE_OPTS + opts.compile,
        module_compile_opts = opts.native if target == "sys" else [],
        link_opts = [opt for opt in cc_link_line if opt not in _DROPPED_LINK_OPTS] + [opts.link],
    )

def _cc_options(ctx):
    cc = find_cc_toolchain(ctx)
    features = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    link_line = cc_common.get_memory_inefficient_command_line(
        feature_configuration = features,
        action_name = ACTION_NAMES.cpp_link_executable,
        variables = cc_common.create_link_variables(feature_configuration = features, cc_toolchain = cc),
    )
    mode = _compilation_mode(lambda name: cc_common.is_enabled(feature_name = name, feature_configuration = features))
    return _mode_options(mode, ctx.attr.target, link_line)

def _ocaml_toolchain_adapter_impl(ctx):
    opts = _cc_options(ctx)
    version = ctx.attr.version[BuildSettingInfo].value
    return [platform_common.ToolchainInfo(
        name = ctx.label.name,
        host = ctx.attr.host,
        target = ctx.attr.target,
        compiler = ctx.file.compiler,
        sigcompiler = ctx.file.sigcompiler,
        version = struct(version = version, major = int(version.split(".")[0])),
        compile_opts = opts.compile_opts,
        module_compile_opts = opts.module_compile_opts,
        cc_link_env_vars = None,
        cc_link_opts = opts.link_opts,
        linkopts = None,
        default_runtime = ctx.file.default_runtime,
        std_runtime = ctx.file.std_runtime,
        dbg_runtime = ctx.file.dbg_runtime,
        instrumented_runtime = ctx.file.instrumented_runtime,
        pic_runtime = ctx.file.pic_runtime,
        shared_runtime = ctx.file.shared_runtime,
        stublibs = ctx.files.stublibs,
        stublibs_path = "",
        ocamllex = ctx.file.ocamllex,
        ocamlyacc = ctx.file.ocamlyacc,
        objinfo = ctx.file.objinfo,
        cmtinfo = ctx.file.ocamlcmt,
        ocamldoc = ctx.file.ocamldoc,
    )]

def _tool(doc):
    return attr.label(allow_single_file = True, executable = True, cfg = "exec", doc = doc)

def _runtime(doc):
    return attr.label(allow_single_file = True, doc = doc)

ocaml_toolchain_adapter = rule(
    implementation = _ocaml_toolchain_adapter_impl,
    doc = "One OCaml toolchain: its compilers, tools and runtimes, and the options the C toolchain and compilation mode imply.",
    attrs = {
        "host": attr.string(default = "local", doc = "The emitter the compiler itself runs as: vm or sys."),
        "target": attr.string(default = "local", doc = "The emitter of the code it compiles: vm (bytecode) or sys (native)."),
        "compiler": _tool("The compiler of modules."),
        "sigcompiler": _tool("The compiler of signatures."),
        "version": attr.label(providers = [BuildSettingInfo], doc = "A string setting holding the compiler version."),
        "default_runtime": _runtime("The runtime library native executables link."),
        "std_runtime": _runtime("The standard native runtime library."),
        "dbg_runtime": _runtime("The debug native runtime library."),
        "instrumented_runtime": _runtime("The instrumented native runtime library."),
        "pic_runtime": _runtime("The position-independent native runtime library."),
        "shared_runtime": _runtime("The shared native runtime library."),
        "stublibs": attr.label_list(allow_files = True, doc = "The C stub libraries ocamlrun loads."),
        "ocamllex": _tool("The lexer generator."),
        "ocamlyacc": _tool("The parser generator."),
        "objinfo": _tool("The object file dumper."),
        "ocamlcmt": _tool("The .cmt file reader."),
        "ocamldoc": _tool("The documentation generator."),
    },
    provides = [platform_common.ToolchainInfo],
    fragments = ["cpp"],
    toolchains = use_cc_toolchain(),
)

def _ocaml_toolchain_profile_impl(ctx):
    return [platform_common.ToolchainInfo(
        name = ctx.label.name,
        compile_opts = ctx.attr.compile_opts,
        archive_opts = ctx.attr.archive_opts,
        link_opts = ctx.attr.link_opts,
    )]

ocaml_toolchain_profile = rule(
    implementation = _ocaml_toolchain_profile_impl,
    doc = "Extra compile, archive and link options for one OCaml toolchain.",
    attrs = {
        "compile_opts": attr.string_list(doc = "Options for module and signature compiles."),
        "archive_opts": attr.string_list(doc = "Options for archive links."),
        "link_opts": attr.string_list(doc = "Options for executable links."),
    },
    provides = [platform_common.ToolchainInfo],
)
