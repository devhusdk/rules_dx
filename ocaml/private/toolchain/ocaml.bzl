"""OCaml toolchains over one installed conda-forge tree."""

load("@bazel_skylib//rules/directory:providers.bzl", "DirectoryInfo")
load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc:cc_library.bzl", "cc_library")
load("@rules_cc//cc:find_cc_toolchain.bzl", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("//cli/launcher:defs.bzl", "multicall_link")
load("//core:platform_key.bzl", "exe_name", "path_list_separator", "target_is_windows", "windows_os_attr")
load("//ocaml/private/rules:import.bzl", "ocaml_import")

visibility("public")

STDLIB = "lib/ocaml"

STUBLIBS = STDLIB + "/stublibs"

RESOURCE_DIR = "-resource-dir="

_COMPILE_OPTS = ["-keep-locs", "-short-paths", "-strict-formats", "-strict-sequence"]

DROPPED_LINK_OPTS = ["-lc++", "-fobjc-link-runtime", "-headerpad_max_install_names", "-lm"]

_MODE_OPTS = {
    "dbg": struct(link = "-O0", compile = ["-opaque", "-g", "-bin-annot"], native = []),
    "fastbuild": struct(link = "-O0", compile = ["-opaque", "-bin-annot"], native = ["-linscan"]),
    "opt": struct(link = "-Ofast", compile = ["-noassert"], native = ["-O3"]),
}

_COMPILERS = {
    "sys": "ocamlopt",
    "vm": "ocamlc",
}

_LIBRARIES = {
    "compiler_libs": struct(archive = "compiler-libs/ocamlcommon", stubs = ["libcomprmarsh"], deps = []),
    "str": struct(archive = "str/str", stubs = ["libcamlstrnat"], deps = []),
    "threads": struct(archive = "threads/threads", stubs = ["libthreadsnat"], deps = [":unix"]),
    "unix": struct(archive = "unix/unix", stubs = ["libunixnat"], deps = []),
}

_COMPILE_STDLIB = {
    "sys": [STDLIB + "/*.cmi", STDLIB + "/*.cmx"],
    "vm": [STDLIB + "/*.cmi"],
}

def archive_ext(windows):
    """Returns the extension of the static archives ocamlopt reads and writes."""
    return ".lib" if windows else ".a"

def object_ext(windows):
    """Returns the extension of the object files ocamlopt reads and writes."""
    return ".obj" if windows else ".o"

def _link_stdlib(emitter, windows):
    if emitter == "vm":
        return [STDLIB + "/std_exit.cmo", STDLIB + "/stdlib.cma"]
    return [
        STDLIB + "/libasmrun*" + archive_ext(windows),
        STDLIB + "/std_exit.cmx",
        STDLIB + "/std_exit" + object_ext(windows),
        STDLIB + "/stdlib" + archive_ext(windows),
        STDLIB + "/stdlib.cmxa",
    ] + ([STDLIB + "/flexdll/*.obj"] if windows else [])

_DRIVER_PREFIX = "conda-ocaml-"

_NATIVE_CC_TOOLS = ["ar", "as", "cc", "ld", "mkdll", "mkexe", "ranlib"]

_MSVC_TOOLS = ["cl", "link", "ml64"]

def native_cc_env(cc, assembler, linker, archiver, path, macos = False, macos_minimum_os = None, lib = None, link_env = {}, dll_linker = None, lld = False, reproducible = False):
    """Returns the CONDA_OCAML_* variables that point ocamlopt at the given C tools, and its PATH."""
    env = dict(link_env)
    dll_linker = dll_linker or linker
    env.update({
        "CONDA_OCAML_AR": archiver,
        "CONDA_OCAML_AS": assembler + " -x assembler -c",
        "CONDA_OCAML_CC": cc,
        "CONDA_OCAML_MKDLL": dll_linker + " -shared",
        "CONDA_OCAML_MKEXE": linker,
        "PATH": path,
    })
    if lib:
        env["DX_OCAML_LIB"] = lib
    if macos:
        if macos_minimum_os:
            env["MACOSX_DEPLOYMENT_TARGET"] = str(macos_minimum_os)
        env["CONDA_OCAML_MKDLL"] = dll_linker + " -shared -undefined dynamic_lookup"
        if "libtool" in archiver:
            env["CONDA_OCAML_AR"] = _DRIVER_PREFIX + "ar"
            env["DX_OCAML_LIBTOOL"] = archiver
    if lld:
        env["CONDA_OCAML_MKEXE"] += " -fuse-ld=lld"
        env["CONDA_OCAML_MKDLL"] += " -fuse-ld=lld"
    if reproducible:
        env["CONDA_OCAML_MKEXE"] += " -Wl,-reproducible"
        env["CONDA_OCAML_MKDLL"] += " -Wl,-reproducible"
    return env

def find_basename(files, basename):
    """Returns the file with the given basename."""
    for file in files:
        if file.basename == basename:
            return file
    fail("no {} among the files of the C toolchain".format(basename))

def msvc_assembler(files):
    """Returns ml64.exe and the runtime libraries beside it, from the MSVC host tools; ocamlopt writes MASM, which clang-cl cannot assemble.

    A Windows host may unpack the directory as HostX64, so the match ignores case.
    """
    tools = [f for f in files if f.dirname.lower().endswith("/bin/hostx64/x64")]
    ml64 = [f for f in tools if f.basename == "ml64.exe"]
    return ml64 + [f for f in tools if f.basename.startswith("vcruntime140")]

def msvc_runtime_path(target):
    """Returns the directory of msvcrt.lib. OCaml's runtime always links the DLL CRT, whose libraries the C toolchain leaves out of LIB in a static CRT configuration."""
    return target[DirectoryInfo].path

def _last_flag_value(line, flag):
    return ([""] + [arg.removeprefix(flag) for arg in line if arg.startswith(flag)])[-1]

def clang_runtime_path(compile_line, link_line):
    """Returns the directory of the Clang runtime libraries in the resource directory of the link, or nothing without one. An instrumented C object names clang_rt.profile.lib, which flexlink looks up in LIB."""
    resource_dir = _last_flag_value(link_line, RESOURCE_DIR)
    target = _last_flag_value(compile_line, "--target=")
    return "{}/lib/{}".format(resource_dir, target) if resource_dir and target else ""

def msvc_env(assembler, linker, objcopy, path, lib, compiler = ""):
    """Returns the variables that point the ml64, link and cl drivers at the given C tools, and the PATH and LIB of ocamlopt, the latter from a list of directories."""
    env = {"DX_OCAML_MSVC_LINK": linker, "DX_OCAML_MSVC_OBJCOPY": objcopy, "LIB": path_list_separator(True).join([directory for directory in lib if directory]), "PATH": path}
    if assembler:
        env["DX_OCAML_MSVC_ML64"] = assembler
    if compiler:
        env["DX_OCAML_MSVC_CL"] = compiler
    return env

def cc_drivers(ctx, windows):
    """Declares dx under every program name ocamlopt calls; returns their directory and the files they run from."""
    tools = _MSVC_TOOLS if windows else [_DRIVER_PREFIX + tool for tool in _NATIVE_CC_TOOLS]
    drivers = [multicall_link(ctx, ctx.label.name + "_cc/" + tool, ctx.executable._dx, windows) for tool in tools]
    return struct(
        dirname = drivers[0].link.dirname,
        files = depset([file for driver in drivers for file in driver.files]).to_list(),
    )

def _compile_launcher(ctx):
    """Declares dx as the program every compile action runs; it maps the sandbox directory out of the outputs."""
    return multicall_link(ctx, ctx.label.name + "_cc/dx-ocaml-compile", ctx.executable._dx, target_is_windows(ctx))

def _compiler_lib(ctx):
    return ctx.file.compiler.dirname.rpartition("/")[0] + "/lib"

def _mode_opts(features):
    for mode in ["opt", "dbg"]:
        if cc_common.is_enabled(feature_name = mode, feature_configuration = features):
            return _MODE_OPTS[mode]
    return _MODE_OPTS["fastbuild"]

def _compile_env(cc, env):
    """Returns env for a path mapped compile: the values Bazel can map, which start with a generated tool, and the others without PATH, which the launcher sets, and LIB, which only a link reads."""
    generated = {f.path: f for f in cc.all_files.to_list() if not f.is_source}
    mapped = []
    fixed = {}
    for name, value in env.items():
        path, space, flags = value.partition(" ")
        if path in generated:
            mapped.append(struct(file = generated[path], format = "--env=" + name + "=%s" + space + flags))
        elif name not in ["LIB", "PATH"]:
            fixed[name] = value
    return struct(fixed = fixed, mapped = mapped)

def _native_fields(ctx, cc, features, mode, compiler_env):
    tool = lambda action: cc_common.get_tool_for_action(feature_configuration = features, action_name = action)
    link_line = cc_common.get_memory_inefficient_command_line(
        feature_configuration = features,
        action_name = ACTION_NAMES.cpp_link_executable,
        variables = cc_common.create_link_variables(feature_configuration = features, cc_toolchain = cc),
    )
    link_env = cc_common.get_environment_variables(
        feature_configuration = features,
        action_name = ACTION_NAMES.cpp_link_executable,
        variables = cc_common.empty_variables(),
    )
    windows = target_is_windows(ctx)
    drivers = cc_drivers(ctx, windows)
    if windows:
        separator = path_list_separator(windows)
        compile_line = cc_common.get_memory_inefficient_command_line(
            feature_configuration = features,
            action_name = ACTION_NAMES.c_compile,
            variables = cc_common.create_compile_variables(feature_configuration = features, cc_toolchain = cc),
        )
        assembler = msvc_assembler(ctx.files.msvc_host_tools)
        objcopy = find_basename(ctx.files.msvc_host_tools, "llvm-objcopy.exe")
        zstd = ctx.actions.declare_file(ctx.label.name + "_lib/zstd.lib")
        ctx.actions.symlink(output = zstd, target_file = ctx.file.msvc_zstd)
        env = compiler_env | msvc_env(
            assembler = assembler[0].path if assembler else "",
            linker = find_basename(cc.all_files.to_list(), "lld-link.exe").path,
            objcopy = objcopy.path,
            path = separator.join([drivers.dirname, ctx.file.compiler.dirname]),
            lib = [zstd.dirname, link_env.get("LIB", ""), msvc_runtime_path(ctx.attr.msvc_runtime), clang_runtime_path(compile_line, link_line)],
        )
        return {
            "cc_link_env_vars": env,
            "module_compile_env": _compile_env(cc, env),
            "module_compile_opts": mode.native,
            "native_files": depset(drivers.files + assembler + [objcopy, zstd] + ctx.files.msvc_runtime, transitive = [cc.all_files]),
            "target": "sys",
        }
    env = compiler_env | {"DX_OCAML_AS_CLANG_DEBUG_PREFIX_MAP": "1"} | native_cc_env(
        cc = tool(ACTION_NAMES.c_compile),
        assembler = tool(ACTION_NAMES.assemble),
        linker = tool(ACTION_NAMES.cpp_link_executable),
        archiver = tool(ACTION_NAMES.cpp_link_static_library),
        path = drivers.dirname,
        macos = ctx.target_platform_has_constraint(ctx.attr._macos[platform_common.ConstraintValueInfo]),
        macos_minimum_os = ctx.fragments.apple.macos_minimum_os_flag,
        lib = _compiler_lib(ctx),
        link_env = link_env,
    )
    return {
        "cc_link_env_vars": env,
        "cc_link_opts": [opt for opt in link_line if opt not in DROPPED_LINK_OPTS] + [mode.link],
        "module_compile_env": _compile_env(cc, env),
        "module_compile_opts": mode.native,
        "native_files": depset(drivers.files, transitive = [cc.all_files]),
        "target": "sys",
    }

def _dx_ocaml_toolchain_impl(ctx):
    cc = find_cc_toolchain(ctx)
    features = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    mode = _mode_opts(features)
    launcher = _compile_launcher(ctx)
    compiler_env = {"DX_OCAML_COMPILER": ctx.file.compiler.path, "OCAMLLIB": _compiler_lib(ctx) + "/ocaml"}
    windows = target_is_windows(ctx)
    fields = {
        "archive_ext": archive_ext(windows),
        "cc_link_env_vars": compiler_env,
        "cc_link_opts": [],
        "compile_opts": _COMPILE_OPTS + mode.compile,
        "compile_stdlib": depset(ctx.files.compile_stdlib),
        "compiler": launcher.link,
        "compiler_env": compiler_env,
        "compiler_files": depset(launcher.files + [ctx.executable._dx, ctx.file.compiler] + ctx.files.runtime_libs),
        "dllibs": ctx.files.dllibs,
        "link_stdlib": depset(ctx.files.link_stdlib),
        "module_compile_env": struct(fixed = compiler_env, mapped = []),
        "module_compile_opts": [],
        "native_files": depset(),
        "object_ext": object_ext(windows),
        "ocamllex": ctx.file.ocamllex,
        "ocamllex_files": depset([ctx.file.ocamllex] + ctx.files.runtime_libs),
        "target": "vm",
        "windows": windows,
    }
    if ctx.attr.native:
        fields.update(_native_fields(ctx, cc, features, mode, compiler_env))
    return [platform_common.ToolchainInfo(**fields)]

dx_ocaml_toolchain = rule(
    implementation = _dx_ocaml_toolchain_impl,
    doc = "One OCaml toolchain: a compiler, the files it reads, and the options the C toolchain and compilation mode imply.",
    attrs = {
        "compiler": attr.label(allow_single_file = True, mandatory = True, doc = "The compiler; the lib directory beside its bin directory is searched when linking."),
        "dllibs": attr.label_list(allow_files = True, mandatory = True, doc = "Stub libraries ocamlrun loads."),
        "compile_stdlib": attr.label(allow_files = True, mandatory = True, doc = "The standard library files a compile reads."),
        "link_stdlib": attr.label(allow_files = True, mandatory = True, doc = "The standard library files an executable link reads."),
        "ocamllex": attr.label(allow_single_file = True, executable = True, cfg = "exec", mandatory = True, doc = "The lexer generator."),
        "native": attr.bool(default = False, doc = "Whether ocamlopt assembles and links with the C toolchain."),
        "msvc_host_tools": attr.label_list(allow_files = True, cfg = "exec", doc = "The MSVC host tools, whose ml64.exe assembles what ocamlopt writes on Windows, and llvm-objcopy.exe."),
        "msvc_runtime": attr.label(providers = [DirectoryInfo], doc = "The import libraries of the DLL CRT, which OCaml's runtime links on Windows."),
        "msvc_zstd": attr.label(allow_single_file = [".lib"], doc = "The static zstd library, which the compiler library links by the name zstd.lib on Windows."),
        "runtime_libs": attr.label_list(allow_files = True, default = [], doc = "Shared libraries and the bytecode runtime the compiler and the lexer generator load; every action that runs one stages them."),
        "_dx": attr.label(default = Label("@dx_prebuilt//dx:ocaml_dune"), executable = True, cfg = "exec"),
        "_exec_launcher": attr.label(default = Label("@dx_prebuilt//:launcher"), executable = True, cfg = "exec"),
        "_macos": attr.label(default = Label("@platforms//os:macos")),
        "_windows_os": windows_os_attr(),
    },
    toolchains = use_cc_toolchain(),
    fragments = ["apple", "cpp"],
)

def dist_program(name, native, windows):
    """Returns the path of a compiler program: the native .opt build, or the bytecode one in a cell without native code."""
    return exe_name("bin/" + name + (".opt" if native else ""), windows)

def runtime_lib_globs(native, windows):
    """Returns the globs of what a compiler program loads. A bytecode program starts the ocamlrun of its own version, which it finds beside itself."""
    if not windows:
        return ["lib/*.so*", "lib/*.dylib"]
    return ["bin/*.dll", "bin/flexlink.exe"] + ([] if native else ["bin/ocamlrun-*.exe"])

def _compiler_library(name, library, compiled, windows):
    """Declares one library that comes with the compiler."""
    archive = "{}/{}".format(STDLIB, library.archive)
    root = archive.rpartition("/")[0] + "/"
    sys = Label("//ocaml/private/toolchain:emitter_sys")
    ext = archive_ext(windows)
    bytecode = archive + ".cma"
    ocaml_import(
        name = name,
        afiles = select({
            sys: ["{}/{}{}".format(STDLIB, stub, ext) for stub in library.stubs] + [archive + ext],
            "//conditions:default": [],
        }) if compiled else [],
        archive = select({
            sys: archive + ".cmxa",
            "//conditions:default": bytecode,
        }) if compiled else bytecode,
        sigs = native.glob([root + "*.cmi"] + ([root + "*.cmx"] if compiled else [])),
        deps = library.deps,
    )

def dx_ocaml_dist(name, emitters, licenses, version_file, windows = False):
    """Declares the OCaml toolchains of one installed conda tree."""
    compiled = "sys" in emitters
    native.filegroup(name = name, srcs = [":licenses", ":version_file"])
    native.filegroup(name = "stdlib", srcs = native.glob([STDLIB + "/**"]))
    native.filegroup(name = "stdlib_cmis", srcs = native.glob([STDLIB + "/*.cmi"]))
    cc_library(
        name = "headers",
        hdrs = native.glob([STDLIB + "/caml/**/*.h"]),
        includes = [STDLIB],
        textual_hdrs = native.glob([STDLIB + "/caml/**/*.tbl"], allow_empty = True),
    )
    native.filegroup(name = "stublibs", srcs = native.glob([STUBLIBS + ("/*.dll" if windows else "/*.so")]))
    native.filegroup(name = "runtime_libs", srcs = native.glob(runtime_lib_globs(compiled, windows), allow_empty = True))
    native.filegroup(
        name = "ocamlrun",
        srcs = [exe_name("bin/ocamlrun", windows)],
        data = [":runtime_libs", ":stublibs", STDLIB + "/ld.conf"],
    )
    native.filegroup(name = "tree", srcs = native.glob(["bin/**", "lib/**", "include/**", "share/**"], exclude = ["**/*.conda"]))
    native.filegroup(name = "licenses", srcs = licenses)
    native.filegroup(name = "version_file", srcs = [version_file])
    for emitter in emitters:
        native.filegroup(name = emitter + "_compile_stdlib", srcs = native.glob(_COMPILE_STDLIB[emitter]))
        native.filegroup(name = emitter + "_link_stdlib", srcs = native.glob(_link_stdlib(emitter, windows)))
        dx_ocaml_toolchain(
            name = emitter,
            compile_stdlib = ":" + emitter + "_compile_stdlib",
            compiler = dist_program(_COMPILERS[emitter], compiled, windows),
            dllibs = [":stublibs"],
            link_stdlib = ":" + emitter + "_link_stdlib",
            msvc_host_tools = [Label("//ocaml/private/toolchain:msvc_host_tools")] if windows and emitter == "sys" else [],
            msvc_runtime = Label("//ocaml/private/toolchain:msvc_runtime") if windows and emitter == "sys" else None,
            msvc_zstd = "lib/zstd_static.lib" if windows and emitter == "sys" else None,
            native = emitter == "sys",
            ocamllex = dist_program("ocamllex", compiled, windows),
            runtime_libs = [":runtime_libs"],
        )
    for library in sorted(_LIBRARIES):
        _compiler_library(library, _LIBRARIES[library], compiled, windows)
