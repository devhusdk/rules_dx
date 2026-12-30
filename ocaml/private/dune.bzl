"""Runs dune inside Bazel actions with the pinned native OCaml toolchain."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc:find_cc_toolchain.bzl", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core:platform_key.bzl", "exe_name", "path_list_separator", "target_is_windows", "windows_os_attr")
load("//core:wrapper.bzl", "dx_language_kwargs")
load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE", "coreutils")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//ocaml/private/rules:deps.bzl", "deps_depset", "merge_deps")
load("//ocaml/private/rules:dune_site.bzl", "compile_dune_site", "dune_site_interfaces", "dune_site_libraries", "is_dune_site")
load("//ocaml/private/rules:providers.bzl", "OCamlDepsInfo", "OCamlExecutableInfo")
load("//ocaml/private/toolchain:ocaml.bzl", "DROPPED_LINK_OPTS", "RESOURCE_DIR", "archive_ext", "cc_drivers", "clang_runtime_path", "find_basename", "msvc_assembler", "msvc_env", "msvc_runtime_path", "native_cc_env")
load("//ocaml/private/toolchain:repos.bzl", "EXEC_TOOLCHAIN_TYPE")
load(":dune_cc_libs.bzl", "DUNE_CC_LIBS_ATTRS", "DuneCcLibsInfo", "dune_cc_env", "dune_cc_libs")
load(":kwargs.bzl", "OCAML_NATIVE_COMPATIBLE_WITH")

visibility("public")

_COVERAGE_FEATURES = ["coverage", "gcc_coverage_map_format", "llvm_coverage_map_format"]

_DRIVER = "driver"

_SHELL_TOOLCHAIN_TYPE = "@rules_shell//shell:toolchain_type"

_TOOLCHAINS = use_cc_toolchain() + [COREUTILS_TOOLCHAIN_TYPE, EXEC_TOOLCHAIN_TYPE]

# Why: `_macos` is the constraint the rule reads to tell the target OS, not a restriction.
_TOOL_ATTRS = {
    "jobs": attr.int(default = 4, doc = "Dune parallelism."),
    "_dx": attr.label(default = Label("@dx_prebuilt//dx:ocaml_dune"), executable = True, cfg = "exec"),
    "_exec_launcher": attr.label(default = Label("@dx_prebuilt//:launcher"), executable = True, cfg = "exec"),
    "_macos": attr.label(default = "@platforms//os:macos"),
    "_msvc_host_tools": attr.label(default = "//ocaml/private/toolchain:msvc_host_tools", cfg = "exec", allow_files = True),
    "_msvc_runtime": attr.label(default = "//ocaml/private/toolchain:msvc_runtime"),
    "_tree": attr.label(default = "@dx_ocaml_toolchains//:tree", cfg = "exec", allow_files = True),
    "_windows_os": windows_os_attr(),
}

_WORKSPACE_ATTRS = _TOOL_ATTRS | {
    "dune": attr.label(mandatory = True, executable = True, cfg = "exec", doc = "The dune executable, for example a dx_dune_bootstrap target."),
    "srcs": attr.label_list(allow_files = True, mandatory = True, doc = "Every file of the workspace."),
    "workspace": attr.label(allow_single_file = True, mandatory = True, doc = "The workspace's root dune-project file."),
}

def _abs(path):
    return path if path.startswith("/") or path[1:2] == ":" else "$ROOT/" + path

def _abs_list(paths, separator):
    return separator.join([_abs(path) for path in paths.split(separator) if path])

def _find(files, suffix):
    for f in files:
        if f.path.endswith(suffix):
            return f
    fail("the OCaml install tree has no " + suffix)

def xcode_env(link_env):
    """Returns whether the C toolchain's link env already names an Xcode SDK."""
    return "APPLE_SDK_PLATFORM" in link_env or "SDKROOT" in link_env

def sdk_root(files):
    """Returns the path of the C toolchain's sysroot directory in `files`."""
    for f in files:
        if f.basename == "sysroot":
            return f.path
    for f in files:
        head, found, _ = f.path.partition("/sysroot/")
        if found:
            return head + "/sysroot"
    fail("the C toolchain has neither an Xcode SDK env nor the @macos_sdk sysroot")

def absolute_flag(flag):
    """Returns a C toolchain flag with the execroot path in it, if any, made absolute; dune runs the C tools in another working directory."""
    for root in ["bazel-out/", "external/"]:
        prefix, found, path = flag.partition(root)
        if found:
            return prefix + "$ROOT/" + found + path
    return flag

def one_resource_dir(flags):
    """Returns the flags without the Clang resource directories that a later one overrides."""
    last = ([None] + [flag for flag in flags if flag.startswith(RESOURCE_DIR)])[-1]
    return [flag for flag in flags if flag == last or not flag.startswith(RESOURCE_DIR)]

def _compile_flags(features, cc):
    return cc_common.get_memory_inefficient_command_line(
        feature_configuration = features,
        action_name = ACTION_NAMES.c_compile,
        variables = cc_common.create_compile_variables(feature_configuration = features, cc_toolchain = cc),
    )

def _link_flags(features, cc, action):
    line = cc_common.get_memory_inefficient_command_line(
        feature_configuration = features,
        action_name = action,
        variables = cc_common.create_link_variables(
            feature_configuration = features,
            cc_toolchain = cc,
            is_linking_dynamic_library = action == ACTION_NAMES.cpp_link_dynamic_library,
        ),
    )
    return [absolute_flag(flag) for flag in line if flag not in DROPPED_LINK_OPTS]

def _coverage_link_flags(ctx, cc, features):
    """Returns the link flags that only coverage adds, for the instrumented C libraries a package links with."""
    covered = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    plain = _link_flags(features, cc, ACTION_NAMES.cpp_link_executable)
    return [flag for flag in _link_flags(covered, cc, ACTION_NAMES.cpp_link_executable) if flag not in plain]

def _directory_flags(features, cc, prefixes):
    """Returns the C toolchain's compile flags with the given prefixes, whose directories dune reads from another working directory."""
    line = _compile_flags(features, cc)
    return [prefix + _abs(arg.removeprefix(prefix)) for arg in line for prefix in prefixes if arg.startswith(prefix)]

def _msvc_env(ctx, cc, features, compiler, tool, applets):
    separator = path_list_separator(True)
    link_env = cc_common.get_environment_variables(
        feature_configuration = features,
        action_name = ACTION_NAMES.cpp_link_executable,
        variables = cc_common.empty_variables(),
    )
    runtime = clang_runtime_path(_compile_flags(features, cc), _link_flags(features, cc, ACTION_NAMES.cpp_link_executable))
    drivers = cc_drivers(ctx, True)
    assembler = msvc_assembler(ctx.files._msvc_host_tools)
    objcopy = find_basename(ctx.files._msvc_host_tools, "llvm-objcopy.exe")
    return struct(
        env = msvc_env(
            assembler = _abs(assembler[0].path) if assembler else "",
            linker = _abs(find_basename(cc.all_files.to_list(), "lld-link.exe").path),
            objcopy = _abs(objcopy.path),
            path = separator.join([_abs(drivers.dirname), _abs(compiler.dirname), _abs(applets.path)]),
            lib = [_abs_list(link_env.get("LIB", ""), separator), _abs(msvc_runtime_path(ctx.attr._msvc_runtime)), runtime],
            compiler = " ".join([tool(ACTION_NAMES.c_compile)] + _directory_flags(features, cc, [RESOURCE_DIR, "/imsvc"])),
        ),
        inputs = depset(ctx.files._tree + ctx.files._msvc_runtime + drivers.files + assembler + [objcopy, ctx.executable._dx], transitive = [cc.all_files, applets.files]),
        ocaml_bin = compiler.dirname,
        coverage_link_flags = [],
    )

def _env(ctx, tree):
    cc = find_cc_toolchain(ctx)
    features = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features + _COVERAGE_FEATURES,
    )
    tool = lambda action: _abs(cc_common.get_tool_for_action(feature_configuration = features, action_name = action))
    windows = target_is_windows(ctx)
    compiler = _find(tree, "/bin/" + exe_name("ocamlopt.opt", windows))
    if windows:
        return _msvc_env(ctx, cc, features, compiler, tool, coreutils(ctx))
    link_env = {
        key: _abs(value) if "/" in value and not value.startswith("-") else value
        for key, value in cc_common.get_environment_variables(
            feature_configuration = features,
            action_name = ACTION_NAMES.cpp_link_executable,
            variables = cc_common.empty_variables(),
        ).items()
    }
    drivers = cc_drivers(ctx, windows)
    macos = ctx.target_platform_has_constraint(ctx.attr._macos[platform_common.ConstraintValueInfo])
    xcode = macos and xcode_env(link_env)
    applets = coreutils(ctx)
    if macos:
        compile_flags = _directory_flags(features, cc, [RESOURCE_DIR])
        link_flags = []
        dll_link_flags = []
    else:
        link_flags = _link_flags(features, cc, ACTION_NAMES.cpp_link_executable)
        dll_link_flags = _link_flags(features, cc, ACTION_NAMES.cpp_link_dynamic_library)
        compile_flags = one_resource_dir([absolute_flag(flag) for flag in _compile_flags(features, cc)] + ["-Qunused-arguments"] + link_flags)
    env = native_cc_env(
        cc = " ".join([tool(ACTION_NAMES.c_compile)] + compile_flags),
        assembler = tool(ACTION_NAMES.assemble),
        linker = " ".join([tool(ACTION_NAMES.cpp_link_executable)] + link_flags),
        dll_linker = " ".join([tool(ACTION_NAMES.cpp_link_executable)] + dll_link_flags),
        archiver = tool(ACTION_NAMES.cpp_link_static_library),
        path = ":".join([_abs(drivers.dirname), _abs(compiler.dirname), _abs(applets.path)]),
        macos = macos,
        macos_minimum_os = ctx.fragments.apple.macos_minimum_os_flag,
        link_env = link_env,
        lld = macos and not xcode,
        reproducible = cc_common.is_enabled(feature_configuration = features, feature_name = "reproducible_linker_flag"),
    )
    if macos and not xcode:
        env["SDKROOT"] = _abs(sdk_root(cc.all_files.to_list()))
    env["DX_OCAML_AS_CLANG_DEBUG_PREFIX_MAP"] = "1"
    return struct(
        env = env,
        inputs = depset(tree + drivers.files + [ctx.executable._dx], transitive = [cc.all_files, applets.files]),
        ocaml_bin = compiler.dirname,
        coverage_link_flags = _coverage_link_flags(ctx, cc, features),
    )

def _context(ctx):
    tree = ctx.attr._tree[DefaultInfo].files.to_list()
    return _env(ctx, tree)

def _args(ctx, context, mode):
    args = ctx.actions.args()
    args.add_all(["ocaml_dune", mode, "--jobs", str(ctx.attr.jobs), "--ocaml-bin", context.ocaml_bin])
    return args

def _exec_dune_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".exe")
    ctx.actions.symlink(output = out, target_file = ctx.executable.dune, is_executable = True)
    return [DefaultInfo(files = depset([out]), executable = out)]

dx_exec_dune = rule(
    implementation = _exec_dune_impl,
    doc = "The dune executable built for the exec platform, so a target that runs it shares the build that actions use.",
    attrs = {"dune": attr.label(mandatory = True, executable = True, cfg = "exec", doc = "The dune executable to run.")},
    executable = True,
)

def _dune_bootstrap_impl(ctx):
    context = _context(ctx)
    scripts = [f for f in ctx.files.srcs if f.path.endswith("/boot/bootstrap.ml")]
    if len(scripts) != 1:
        fail("srcs must hold exactly one boot/bootstrap.ml, found {}".format(len(scripts)))
    out = ctx.actions.declare_file(ctx.label.name + ".exe")
    args = _args(ctx, context, "bootstrap")
    args.add_all(["--source", scripts[0].dirname.removesuffix("/boot"), "--output", out])
    ctx.actions.run(
        executable = ctx.executable._dx,
        arguments = [args],
        env = context.env,
        outputs = [out],
        inputs = depset(ctx.files.srcs, transitive = [context.inputs]),
        mnemonic = "DxDuneBootstrap",
        progress_message = "Bootstrapping dune %{label}",
    )
    return [DefaultInfo(files = depset([out]), executable = out)]

_dx_dune_bootstrap = rule(
    implementation = _dune_bootstrap_impl,
    doc = "Builds the dune executable from dune's own sources with its bootstrap script.",
    attrs = _TOOL_ATTRS | {
        "srcs": attr.label_list(allow_files = True, mandatory = True, doc = "Dune's source tree, including boot/bootstrap.ml."),
    },
    executable = True,
    toolchains = _TOOLCHAINS,
    fragments = ["apple", "cpp"],
)

def _packages(ctx):
    """Returns the installed opam packages dune finds the deps in, the environment that names them, and the C archives they link with."""
    dep_info = [dep[OCamlDepsInfo] for dep in ctx.attr.deps]
    sigs = depset(transitive = [d.sigs for d in dep_info])
    dirs = {_abs(f.dirname): True for f in sigs.to_list() if f.is_directory}
    cc_archives = depset(transitive = [dep[DuneCcLibsInfo].archives for dep in ctx.attr.deps if DuneCcLibsInfo in dep])
    return struct(
        cc_archives = cc_archives,
        env = {"OCAMLPATH": path_list_separator(target_is_windows(ctx)).join(sorted(dirs))} if dirs else {},
        inputs = depset(transitive = [sigs, cc_archives] + [d.archives for d in dep_info] + [d.afiles for d in dep_info]),
    )

def _build_executable(ctx, workspace, srcs, target, packages):
    context = _context(ctx)
    dune = ctx.executable.dune
    out = ctx.actions.declare_file(exe_name(ctx.label.name, target_is_windows(ctx)))
    args = _args(ctx, context, "build")
    args.add_all(["--workspace", workspace.dirname, "--dune", dune, "--target", target, "--output", out])
    ctx.actions.run(
        executable = ctx.executable._dx,
        arguments = [args],
        env = dune_cc_env(context, packages.cc_archives, [], target_is_windows(ctx)) | packages.env,
        outputs = [out],
        inputs = depset(srcs + [dune], transitive = [context.inputs, packages.inputs]),
        mnemonic = "DxDuneBuild",
        progress_message = "Building %{label} with dune",
    )
    return DefaultInfo(files = depset([out]), executable = out)

def _dune_build_impl(ctx):
    return [_build_executable(ctx, ctx.file.workspace, ctx.files.srcs, ctx.attr.target, struct(cc_archives = depset(), env = {}, inputs = depset()))]

_dx_dune_build = rule(
    implementation = _dune_build_impl,
    doc = "Builds one executable target of a vendored dune workspace with the pinned native OCaml toolchain.",
    attrs = _WORKSPACE_ATTRS | {
        "target": attr.string(mandatory = True, doc = "The executable, relative to the workspace root, for example zanuda/src/main.exe."),
    },
    executable = True,
    toolchains = _TOOLCHAINS,
    fragments = ["apple", "cpp"],
)

def driver_project(libraries):
    """Returns the files of the dune project that links ppx libraries into one ppxlib driver."""
    return {
        "dune": "(executable\n (name {})\n (libraries {})\n (link_flags\n  (:standard -linkall)))\n".format(_DRIVER, " ".join({library: True for library in libraries + ["ppxlib"]})),
        "dune-project": "(lang dune 3.0)\n",
        _DRIVER + ".ml": "let () = Ppxlib.Driver.standalone ()\n",
    }

def _ppx_impl(ctx):
    files = {name: ctx.actions.declare_file("{}_{}/{}".format(ctx.label.name, _DRIVER, name)) for name in driver_project([])}
    for name, content in driver_project(ctx.attr.libraries).items():
        ctx.actions.write(files[name], content)
    return [
        _build_executable(ctx, files["dune-project"], files.values(), _DRIVER + ".exe", _packages(ctx)),
        OCamlExecutableInfo(),
    ]

_dx_ocaml_ppx = rule(
    implementation = _ppx_impl,
    doc = "Links the ppx libraries of opam packages into one program that the ppx attribute of OCaml targets takes.",
    attrs = _TOOL_ATTRS | {
        "deps": attr.label_list(mandatory = True, providers = [OCamlDepsInfo], doc = "The opam packages of the libraries, for example @opam//ppx_deriving."),
        "dune": attr.label(default = "//ocaml:dune", executable = True, cfg = "exec", doc = "The dune executable."),
        "libraries": attr.string_list(mandatory = True, allow_empty = False, doc = "The ppx libraries, as (preprocess (pps ...)) in a dune file names them, for example ppx_deriving.show."),
    },
    executable = True,
    toolchains = _TOOLCHAINS,
    fragments = ["apple", "cpp"],
    provides = [DefaultInfo, OCamlExecutableInfo],
)

def _stubs_path(stub, extension):
    folder, slash, name = stub.rpartition("/")
    return folder + slash + "lib" + name + extension

def _shared_name(stub, windows):
    return "dll{}{}".format(stub.rpartition("/")[2], ".dll" if windows else ".so")

def _dune_library_impl(ctx):
    context = _context(ctx)
    dune = ctx.executable.dune
    package = ctx.attr.package
    site = is_dune_site(package)
    libraries = dune_site_libraries(ctx.attr.libraries) if site else ctx.attr.libraries
    native = ctx.attr._emitter[BuildSettingInfo].value == "sys"
    windows = target_is_windows(ctx)
    extension = ".cmxa" if native else ".cma"
    tree = ctx.actions.declare_directory(ctx.label.name + "_ocamlpath/" + package)
    packages = _packages(ctx)
    cc_libs = dune_cc_libs(ctx, windows)
    cc_archives = depset(cc_libs.archives, transitive = [packages.cc_archives])
    declare = lambda path: ctx.actions.declare_file("{}_archive/{}".format(ctx.label.name, path))
    stubs = {path: declare(path) for path in [_stubs_path(stub, archive_ext(windows)) for stub in ctx.attr.stubs]}
    archives = {path: declare(path) for path in [library + extension for library in libraries]}
    afiles = {path: declare(path) for path in [library + archive_ext(windows) for library in libraries if native]}
    shared = {name: declare("shared/" + name) for name in [_shared_name(stub, windows) for stub in ctx.attr.stubs if not native]}
    interfaces = dune_site_interfaces(declare) if site else {}
    outputs = archives.values() + afiles.values() + interfaces.values() + stubs.values() + shared.values()
    args = _args(ctx, context, "library")
    args.add_all(["--workspace", ctx.file.workspace.dirname, "--dune", dune, "--package", package, "--tree", tree.path])
    if not windows:
        args.add("--shell", ctx.toolchains[_SHELL_TOOLCHAIN_TYPE].path)
    for path, file in (archives | afiles | interfaces).items():
        args.add("--archive")
        args.add(path + "=" + file.path)
    for path, file in stubs.items():
        args.add("--stubs")
        args.add(path + "=" + file.path)
    for name, file in shared.items():
        args.add("--shared")
        args.add(name + "=" + file.path)
    for name in ctx.attr.optional_libraries:
        if name in ctx.attr.stubs:
            args.add_all([_stubs_path(name, archive_ext(windows)), _shared_name(name, windows)], before_each = "--optional")
        elif name in ctx.attr.libraries:
            args.add_all([name + extension, name + archive_ext(windows)], before_each = "--optional")
        else:
            fail("optional_libraries names {}, which is in neither libraries nor stubs".format(name))
    ctx.actions.run(
        executable = ctx.executable._dx,
        arguments = [args],
        env = dune_cc_env(context, cc_archives, cc_libs.compile_flags, windows) | packages.env | cc_libs.env,
        outputs = [tree] + outputs,
        inputs = depset(ctx.files.srcs + [dune], transitive = [context.inputs, packages.inputs, cc_archives, cc_libs.inputs]),
        mnemonic = "DxDuneLibrary",
        progress_message = "Building %{label} with dune",
    )
    site_modules = compile_dune_site(ctx, interfaces) if site else struct(ofiles = [], structs = [])
    merged = merge_deps(ctx.attr.deps)
    merge = lambda field, direct: deps_depset(direct, getattr(merged.deps, field))
    cc_infos = merged.ccinfos
    if native and (stubs or cc_libs.libraries):
        cc_infos.append(CcInfo(linking_context = cc_common.create_linking_context(linker_inputs = depset([
            cc_common.create_linker_input(
                owner = ctx.label,
                libraries = depset([
                    cc_common.create_library_to_link(
                        actions = ctx.actions,
                        static_library = file,
                        alwayslink = True,
                    )
                    for file in stubs.values()
                ] + cc_libs.libraries),
                user_link_flags = [flag for linker_input in cc_libs.linker_inputs for flag in linker_input.user_link_flags],
                additional_inputs = depset([file for linker_input in cc_libs.linker_inputs for file in linker_input.additional_inputs]),
            ),
        ]))))
    cc_info = cc_common.merge_cc_infos(cc_infos = cc_infos)
    return [
        DefaultInfo(files = depset([tree] + outputs), runfiles = ctx.runfiles().merge_all(merged.runfiles)),
        OCamlDepsInfo(
            sigs = merge("sigs", [tree]),
            cli_link_deps = merge("cli_link_deps", site_modules.structs + archives.values()),
            archives = merge("archives", archives.values()),
            afiles = merge("afiles", afiles.values()),
            ofiles = merge("ofiles", site_modules.ofiles),
            cc_dsos = merge("cc_dsos", []),
            dllibs = merge("dllibs", shared.values()),
        ),
        cc_info,
        DuneCcLibsInfo(archives = cc_archives),
        OutputGroupInfo(archive = depset(archives.values())),
        QualitySourcesInfo(direct_sources = {}),
    ]

_dx_dune_library = rule(
    implementation = _dune_library_impl,
    doc = "Builds one package of a dune workspace and exposes its libraries to the deps of OCaml targets.",
    attrs = _WORKSPACE_ATTRS | DUNE_CC_LIBS_ATTRS | {
        "deps": attr.label_list(providers = [OCamlDepsInfo], doc = "Other OCaml libraries the package needs."),
        "libraries": attr.string_list(mandatory = True, doc = "The libraries to link, each after those it needs: the dune (name), after its folder in the installed package if it has one, for example unix/lwt_unix. Empty for a package that has only programs."),
        "optional_libraries": attr.string_list(doc = "The libraries and stubs that dune may skip, such as a library marked (optional) whose dependency is missing. Each gets an empty archive; any other that dune does not build fails the build."),
        "package": attr.string(mandatory = True, doc = "The opam package, built with dune build -p."),
        "stubs": attr.string_list(doc = "The C stubs to link, named like libraries, for example unix/lwt_unix_stubs for unix/liblwt_unix_stubs.a."),
        "_emitter": attr.label(default = "//ocaml/private/toolchain:emitter"),
    },
    toolchains = _TOOLCHAINS + [_SHELL_TOOLCHAIN_TYPE, "//ocaml:toolchain_type"],
    fragments = ["apple", "cpp"],
)

def dx_dune_bootstrap(name, **kwargs):
    """Builds the dune executable; the cells with native code are always appended to target_compatible_with."""
    _dx_dune_bootstrap(name = name, **dx_language_kwargs(kwargs, OCAML_NATIVE_COMPATIBLE_WITH))

def dx_dune_build(name, **kwargs):
    """Builds one dune workspace executable; the cells with native code are always appended to target_compatible_with."""
    _dx_dune_build(name = name, **dx_language_kwargs(kwargs, OCAML_NATIVE_COMPATIBLE_WITH))

def ocaml_dune_library(name, **kwargs):
    """Builds a dune library package; the cells with native code are always appended to target_compatible_with."""
    _dx_dune_library(name = name, **dx_language_kwargs(kwargs, OCAML_NATIVE_COMPATIBLE_WITH))

def ocaml_ppx(name, **kwargs):
    """Builds a ppx program; the cells with native code are always appended to target_compatible_with."""
    _dx_ocaml_ppx(name = name, **dx_language_kwargs(kwargs, OCAML_NATIVE_COMPATIBLE_WITH))
