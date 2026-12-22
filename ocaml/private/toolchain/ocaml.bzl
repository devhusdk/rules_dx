"""OCaml toolchains over one installed conda-forge tree."""

load("@bazel_skylib//rules:common_settings.bzl", "string_setting")
load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc:find_cc_toolchain.bzl", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load(":adapter.bzl", "ocaml_toolchain_adapter", "ocaml_toolchain_profile")
load(":pins.bzl", "OCAML_VERSION")

visibility("public")

STDLIB = "lib/ocaml"

STUBLIBS = STDLIB + "/stublibs"

TOOLS = {
    "compiler": "bin/ocamlc.opt",
    "native_compiler": "bin/ocamlopt.opt",
    "ocamllex": "bin/ocamllex.opt",
    "ocamlyacc": "bin/ocamlyacc",
    "vmruntime": "bin/ocamlrun",
}

NATIVE_RUNTIMES = {
    "dbg_runtime": STDLIB + "/libasmrund.a",
    "default_runtime": STDLIB + "/libasmrun.a",
    "instrumented_runtime": STDLIB + "/libasmruni.a",
    "pic_runtime": STDLIB + "/libasmrun_pic.a",
    "shared_runtime": STDLIB + "/libasmrun_shared.so",
    "std_runtime": STDLIB + "/libasmrun.a",
}

_COMPILERS = {
    "sys": TOOLS["native_compiler"],
    "vm": TOOLS["compiler"],
}

_COMPILE_STDLIB = {
    "sys": [STDLIB + "/*.cmi", STDLIB + "/*.cmx"],
    "vm": [STDLIB + "/*.cmi"],
}

_LINK_STDLIB = {
    "sys": [
        STDLIB + "/libasmrun*.a",
        STDLIB + "/std_exit.cmx",
        STDLIB + "/std_exit.o",
        STDLIB + "/stdlib.a",
        STDLIB + "/stdlib.cmxa",
    ],
    "vm": [STDLIB + "/std_exit.cmo", STDLIB + "/stdlib.cma"],
}

def toolchain_fields(info, extra):
    """Returns the fields of one ToolchainInfo with the extra fields added."""
    fields = {key: getattr(info, key) for key in dir(info) if key not in ("to_json", "to_proto")}
    fields.update(extra)
    return fields

_NATIVE_CC_TOOLS = ["ar", "as", "cc", "ld", "mkdll", "mkexe", "ranlib"]

def native_cc_env(cc, assembler, linker, archiver, path, macos = False, lib = None, link_env = {}, lld = False, reproducible = False, stdlib = None):
    """Returns the CONDA_OCAML_* variables that point ocamlopt at the given C tools, and its PATH."""
    env = dict(link_env)
    if stdlib:
        env["OCAMLLIB"] = stdlib
    env.update({
        "CONDA_OCAML_AR": archiver,
        "CONDA_OCAML_AS": assembler + " -x assembler -c",
        "CONDA_OCAML_CC": cc,
        "CONDA_OCAML_MKDLL": linker + " -shared",
        "CONDA_OCAML_MKEXE": linker,
        "PATH": path,
    })
    if lib:
        env["DX_OCAML_LIB"] = lib
    if macos:
        env["CONDA_OCAML_MKDLL"] = linker + " -shared -undefined dynamic_lookup"
        if "libtool" in archiver:
            env["DX_OCAML_LIBTOOL"] = archiver
    if lld:
        env["CONDA_OCAML_MKEXE"] += " -fuse-ld=lld"
        env["CONDA_OCAML_MKDLL"] += " -fuse-ld=lld"
    if reproducible:
        env["CONDA_OCAML_MKEXE"] += " -Wl,-reproducible"
        env["CONDA_OCAML_MKDLL"] += " -Wl,-reproducible"
    return env

def cc_drivers(ctx):
    """Links dx under every program name ocamlopt calls and returns the links."""
    links = []
    for tool in _NATIVE_CC_TOOLS:
        link = ctx.actions.declare_file(ctx.label.name + "_cc/conda-ocaml-" + tool)
        ctx.actions.symlink(output = link, target_file = ctx.executable._dx, is_executable = True)
        links.append(link)
    return links

def _compile_launcher(ctx):
    """Links dx as the program every compile action runs; it maps the sandbox directory out of the outputs."""
    launcher = ctx.actions.declare_file(ctx.label.name + "_cc/dx-ocaml-compile")
    ctx.actions.symlink(output = launcher, target_file = ctx.executable._dx, is_executable = True)
    return launcher

def _compiler_lib(ctx):
    return ctx.file.compiler.dirname.rpartition("/")[0] + "/lib"

def _compiler_stdlib(ctx):
    return _compiler_lib(ctx) + "/ocaml"

def _native_fields(ctx, base):
    cc = find_cc_toolchain(ctx)
    features = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    tool = lambda action: cc_common.get_tool_for_action(feature_configuration = features, action_name = action)
    drivers = cc_drivers(ctx)
    env = dict(base["cc_link_env_vars"])
    env["DX_OCAML_AS_CLANG_DEBUG_PREFIX_MAP"] = "1"
    env.update(native_cc_env(
        cc = tool(ACTION_NAMES.c_compile),
        assembler = tool(ACTION_NAMES.assemble),
        linker = tool(ACTION_NAMES.cpp_link_executable),
        archiver = tool(ACTION_NAMES.cpp_link_static_library),
        path = drivers[0].dirname,
        macos = ctx.target_platform_has_constraint(ctx.attr._macos[platform_common.ConstraintValueInfo]),
        lib = _compiler_lib(ctx),
        stdlib = _compiler_stdlib(ctx),
        link_env = cc_common.get_environment_variables(
            feature_configuration = features,
            action_name = ACTION_NAMES.cpp_link_executable,
            variables = cc_common.empty_variables(),
        ),
    ))
    native_files = depset(drivers, transitive = [cc.all_files])
    return {
        "cc_files": depset(transitive = [base["cc_files"], native_files]),
        "cc_link_env_vars": env,
        "cc_toolchain": "clang",
        "native_files": native_files,
    }

def _dx_ocaml_toolchain_impl(ctx):
    upstream = ctx.attr.adapter[platform_common.ToolchainInfo]
    launcher = _compile_launcher(ctx)
    compiler_files = depset([launcher, ctx.executable._dx, ctx.file.compiler] + ctx.files.runtime_libs)
    compiler_env = {"DX_OCAML_COMPILER": ctx.file.compiler.path, "OCAMLLIB": _compiler_stdlib(ctx)}
    extra = {
        "cc_files": depset(ctx.files.stdlib, transitive = [compiler_files]),
        "cc_link_env_vars": compiler_env,
        "compile_stdlib": depset(ctx.files.compile_stdlib),
        "compiler": launcher,
        "compiler_env": compiler_env,
        "compiler_files": compiler_files,
        "dllibs": ctx.files.dllibs,
        "dllibs_path": ctx.files.dllibs[0].dirname,
        "link_stdlib": depset(ctx.files.link_stdlib),
        "native_files": depset(),
        "sigcompiler": launcher,
        "vmruntime": ctx.executable.vmruntime,
    }
    if ctx.attr.native:
        extra.update(_native_fields(ctx, extra))
    return [platform_common.ToolchainInfo(**toolchain_fields(upstream, extra))]

dx_ocaml_toolchain = rule(
    implementation = _dx_ocaml_toolchain_impl,
    doc = "Adds the bytecode stub libraries and ocamlrun to one rules_ocaml toolchain.",
    attrs = {
        "adapter": attr.label(mandatory = True, providers = [platform_common.ToolchainInfo], doc = "The ocaml_toolchain_adapter target."),
        "compiler": attr.label(allow_single_file = True, mandatory = True, doc = "The compiler; the lib directory beside its bin directory is searched when linking."),
        "dllibs": attr.label_list(allow_files = True, mandatory = True, doc = "Stub libraries ocamlrun loads."),
        "stdlib": attr.label(allow_files = True, mandatory = True, doc = "The standard library tree the compiler finds beside its bin directory; every compile action stages it."),
        "compile_stdlib": attr.label(allow_files = True, mandatory = True, doc = "The standard library files a compile reads."),
        "link_stdlib": attr.label(allow_files = True, mandatory = True, doc = "The standard library files an executable link reads."),
        "native": attr.bool(default = False, doc = "Whether ocamlopt assembles and links with the C toolchain."),
        "runtime_libs": attr.label_list(allow_files = True, default = [], doc = "Shared libraries the compiler loads; every compile action stages them."),
        "vmruntime": attr.label(allow_single_file = True, executable = True, cfg = "exec", mandatory = True, doc = "The ocamlrun interpreter."),
        "_dx": attr.label(default = Label("@dx_prebuilt//dx:ocaml_dune"), executable = True, cfg = "exec"),
        "_macos": attr.label(default = Label("@platforms//os:macos")),
    },
    toolchains = use_cc_toolchain(),
    fragments = ["cpp"],
)

def dx_ocaml_dist(name, emitters, licenses, version_file):
    """Declares the OCaml toolchains of one installed conda tree."""
    native.filegroup(name = name, srcs = [":licenses", ":version_file"])
    string_setting(name = "version", build_setting_default = OCAML_VERSION)
    native.filegroup(name = "stdlib", srcs = native.glob([STDLIB + "/**"]))
    native.filegroup(name = "stdlib_cmis", srcs = native.glob([STDLIB + "/*.cmi"]))
    native.filegroup(name = "stublibs", srcs = native.glob([STUBLIBS + "/*.so"]))
    native.filegroup(name = "runtime_libs", srcs = native.glob(["lib/*.so*", "lib/*.dylib"], allow_empty = True))
    native.filegroup(
        name = "ocamlrun",
        srcs = [TOOLS["vmruntime"]],
        data = [":runtime_libs", ":stublibs", STDLIB + "/ld.conf"],
    )
    native.filegroup(name = "tree", srcs = native.glob(["bin/**", "lib/**", "include/**", "share/**"], exclude = ["**/*.conda"]))
    native.filegroup(name = "licenses", srcs = licenses)
    native.filegroup(name = "version_file", srcs = [version_file])
    for emitter in emitters:
        compiler = _COMPILERS[emitter]
        ocaml_toolchain_adapter(
            name = emitter + "_adapter",
            host = "sys",
            target = emitter,
            compiler = compiler,
            sigcompiler = compiler,
            ocamllex = TOOLS["ocamllex"],
            ocamlyacc = TOOLS["ocamlyacc"],
            stublibs = [":stublibs"],
            version = ":version",
            **(NATIVE_RUNTIMES if emitter == "sys" else {})
        )
        native.filegroup(name = emitter + "_compile_stdlib", srcs = native.glob(_COMPILE_STDLIB[emitter]))
        native.filegroup(name = emitter + "_link_stdlib", srcs = native.glob(_LINK_STDLIB[emitter]))
        dx_ocaml_toolchain(
            name = emitter,
            adapter = ":" + emitter + "_adapter",
            compile_stdlib = ":" + emitter + "_compile_stdlib",
            compiler = compiler,
            dllibs = [":stublibs"],
            link_stdlib = ":" + emitter + "_link_stdlib",
            native = emitter == "sys",
            runtime_libs = [":runtime_libs"],
            stdlib = ":stdlib",
            vmruntime = TOOLS["vmruntime"],
        )
        ocaml_toolchain_profile(name = emitter + "_profile")
