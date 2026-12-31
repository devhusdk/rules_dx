"""Core Lua rules: modules, entry files and the shared launcher."""

load("@rules_cc//cc:find_cc_toolchain.bzl", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core:platform_key.bzl", "exe_name")
load("//core:rlocation.bzl", "repo_relative_path", "runfiles_path")
load(":providers.bzl", "LUA_ENTRY_SUFFIX", "LUA_INTERPRETER_SUFFIX", "LuaEntryInfo", "LuaInfo")

visibility(["//lua", "//lua/private/quality", "//lua/tests"])

LUA_TOOLCHAIN_TYPE = Label("//lua:toolchain_type")

def _join(parts):
    return "/".join([p for p in parts if p])

def _strip_slashes(path):
    path = path.strip()
    for _ in range(len(path)):
        if not path.endswith("/"):
            break
        path = path[:-1]
    return path

def import_root(package, strip_import_prefix):
    """Returns the repo-relative directory module names start from."""
    if not strip_import_prefix:
        return ""
    if strip_import_prefix.startswith("/"):
        return _strip_slashes(strip_import_prefix[1:])
    return _strip_slashes(_join([package, strip_import_prefix]))

def module_name(path, package = "", strip_import_prefix = "", import_prefix = ""):
    """Returns the require name of one repo-relative .lua path, or None."""
    if not path.endswith(".lua"):
        return None
    root = import_root(package, strip_import_prefix)
    rest = path
    if root:
        if not path.startswith(root + "/"):
            return None
        rest = path[len(root) + 1:]
    segments = rest[:-len(".lua")].split("/")
    prefix = [s for s in import_prefix.replace(".", "/").split("/") if s]
    if segments[-1] == "init" and (len(segments) > 1 or prefix):
        segments = segments[:-1]
    segments = prefix + segments
    for segment in segments:
        if not segment or "." in segment:
            return None
    return ".".join(segments)

def entry_lines(main_rlocation, source_repo, modules):
    """Returns the text of one .luaentry file; modules is a list of (name, rlocation) pairs."""
    lines = [main_rlocation, source_repo]
    for name, rlocation in sorted(modules):
        lines.append(name + "\t" + rlocation)
    return "\n".join(lines) + "\n"

def write_entry(ctx, output, main, source_repo, modules):
    """Writes one .luaentry file; main is an rlocation and modules a depset of (name, File) tuples."""
    module_map = _module_map(modules.to_list(), ctx.label)
    ctx.actions.write(output, entry_lines(
        main,
        source_repo,
        [(name, runfiles_path(ctx.workspace_name, f.short_path)) for name, f in module_map.items()],
    ))

def lua_executable_name(name, launcher_basename):
    """Returns the executable file name of one Lua target, keeping the launcher's .exe."""
    return exe_name(name, launcher_basename.endswith(".exe"))

def prefer_own_modules(entries, repo_name):
    """Returns the (name, File) pairs, without the modules of other repositories that repo_name has itself."""
    own = {name: True for name, file in entries if file.owner.repo_name == repo_name}
    return [(name, file) for name, file in entries if name not in own or file.owner.repo_name == repo_name]

def _module_map(entries, label):
    by_name = {}
    for name, file in prefer_own_modules(entries, label.repo_name):
        seen = by_name.get(name)
        if seen == None:
            by_name[name] = file
        elif seen != file:
            fail("%s: module '%s' is provided by both %s and %s" % (label, name, seen.owner, file.owner))
    return by_name

def _own_modules(ctx, srcs):
    out = []
    for src in srcs:
        name = module_name(
            repo_relative_path(src.short_path),
            ctx.label.package,
            ctx.attr.strip_import_prefix,
            ctx.attr.import_prefix,
        )
        if name == None:
            fail("%s: cannot name a module for %s under strip_import_prefix '%s'" % (
                ctx.label,
                src.short_path,
                ctx.attr.strip_import_prefix,
            ))
        out.append((name, src))
    return out

def _validation(ctx, srcs):
    luac = ctx.toolchains[LUA_TOOLCHAIN_TYPE].luac
    outputs = []
    for src in srcs:
        out = ctx.actions.declare_file("_luac/%s/%s.luac" % (ctx.label.name, src.short_path.replace("../", "_ext/")))
        args = ctx.actions.args()
        args.add("-s")
        args.add("-o", out)
        args.add(src)
        ctx.actions.run(
            executable = luac,
            toolchain = LUA_TOOLCHAIN_TYPE,
            arguments = [args],
            inputs = [src],
            outputs = [out],
            mnemonic = "LuacCheck",
            progress_message = "Checking Lua syntax of %{input}",
        )
        outputs.append(out)
    return outputs

def _native(ctx):
    return depset(transitive = [d[LuaInfo].native for d in ctx.attr.deps])

def native_symbol(module):
    """Returns the function that opens one C module, or None for a name C cannot spell."""
    symbol = module.replace(".", "_")
    if not symbol.replace("_", "a").isalnum():
        return None
    return "luaopen_" + symbol

def native_table(modules):
    """Returns the C file that lists the C modules one executable links."""
    names = sorted(modules)
    return "\n".join(
        ['#include "lauxlib.h"', ""] +
        ["int %s(lua_State *state);" % native_symbol(name) for name in names] +
        ["", "extern const luaL_Reg dx_native_modules[];", "const luaL_Reg dx_native_modules[] = {"] +
        ['    {"%s", %s},' % (name, native_symbol(name)) for name in names] +
        ["    {0, 0},", "};", ""],
    )

def _link_launcher(ctx, toolchain, natives):
    by_name = {}
    for module, cc_info in natives:
        if by_name.setdefault(module, cc_info) != cc_info:
            fail("%s: two targets provide the C module '%s'" % (ctx.label, module))
    table = ctx.actions.declare_file(ctx.label.name + "_native/modules.c")
    ctx.actions.write(table, native_table(by_name.keys()))

    cc_toolchain = find_cc_toolchain(ctx)
    features = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc_toolchain,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    launcher = toolchain.launcher_lib
    _, outputs = cc_common.compile(
        name = ctx.label.name + "_native",
        actions = ctx.actions,
        feature_configuration = features,
        cc_toolchain = cc_toolchain,
        srcs = [table],
        compilation_contexts = [launcher.compilation_context],
    )
    linking_contexts = [launcher.linking_context] + [cc_info.linking_context for cc_info in by_name.values()]
    executable = cc_common.link(
        name = ctx.label.name,
        actions = ctx.actions,
        feature_configuration = features,
        cc_toolchain = cc_toolchain,
        compilation_outputs = outputs,
        linking_contexts = linking_contexts,
        output_type = "executable",
    ).executable
    return executable, _dlls_beside(ctx, executable, linking_contexts)

def _dlls_beside(ctx, executable, linking_contexts):
    if not executable.basename.endswith(".exe"):
        return []
    libraries = {
        library.dynamic_library.basename: library.dynamic_library
        for linking_context in linking_contexts
        for linker_input in linking_context.linker_inputs.to_list()
        for library in linker_input.libraries
        if library.dynamic_library and not library.static_library and not library.pic_static_library
    }
    copies = []
    for basename, library in libraries.items():
        if library.dirname == executable.dirname:
            copies.append(library)
            continue
        copy = ctx.actions.declare_file(basename, sibling = executable)
        ctx.actions.symlink(output = copy, target_file = library)
        copies.append(copy)
    return copies

def _collect(ctx, srcs):
    deps = ctx.attr.deps
    own = _own_modules(ctx, srcs)
    modules = depset(own, transitive = [d[LuaInfo].modules for d in deps])
    runfiles = ctx.runfiles(files = srcs + ctx.files.data).merge_all(
        [target[DefaultInfo].default_runfiles for target in ctx.attr.data] +
        [d[LuaInfo].runfiles for d in deps],
    )
    return modules, runfiles

def _lua_library_impl(ctx):
    """Returns the providers of one lua_library."""
    srcs = ctx.files.srcs
    modules, runfiles = _collect(ctx, srcs)
    return [
        DefaultInfo(files = depset(srcs), runfiles = runfiles),
        LuaInfo(modules = modules, native = _native(ctx), runfiles = runfiles),
        OutputGroupInfo(_validation = depset(_validation(ctx, srcs))),
        coverage_common.instrumented_files_info(
            ctx,
            source_attributes = ["srcs"],
            dependency_attributes = ["deps", "data"],
            extensions = ["lua"],
        ),
    ]

def _lua_executable_impl(ctx):
    """Returns the providers of one lua_binary or lua_test."""
    main = ctx.file.main
    srcs = ctx.files.srcs
    own_srcs = [main] + [s for s in srcs if s != main]
    modules, runfiles = _collect(ctx, [s for s in own_srcs if s != main])

    toolchain = ctx.toolchains[LUA_TOOLCHAIN_TYPE]
    natives = _native(ctx).to_list()
    dlls = []
    if natives:
        executable, dlls = _link_launcher(ctx, toolchain, natives)
    else:
        launcher = toolchain.launcher
        executable = ctx.actions.declare_file(lua_executable_name(ctx.label.name, launcher.basename))
        ctx.actions.symlink(output = executable, target_file = launcher, is_executable = True)
    interpreter = ctx.actions.declare_file(lua_executable_name(ctx.label.name + LUA_INTERPRETER_SUFFIX, executable.basename))
    ctx.actions.symlink(output = interpreter, target_file = executable, is_executable = True)
    entry = ctx.actions.declare_file(ctx.label.name + LUA_ENTRY_SUFFIX)
    entry_info = LuaEntryInfo(
        main = runfiles_path(ctx.workspace_name, main.short_path),
        source_repo = ctx.label.repo_name,
        modules = modules,
    )
    write_entry(ctx, entry, entry_info.main, entry_info.source_repo, entry_info.modules)

    runfiles = ctx.runfiles(files = [executable, interpreter, entry, main] + dlls).merge_all([
        runfiles,
        toolchain.launcher_runfiles,
    ])
    env = {
        key: ctx.expand_location(value, ctx.attr.data)
        for key, value in ctx.attr.env.items()
    }
    return [
        DefaultInfo(executable = executable, files = depset([executable, interpreter, entry] + dlls), runfiles = runfiles),
        RunEnvironmentInfo(environment = env),
        entry_info,
        OutputGroupInfo(_validation = depset(_validation(ctx, own_srcs))),
        coverage_common.instrumented_files_info(
            ctx,
            source_attributes = ["srcs", "main"],
            dependency_attributes = ["deps", "data"],
            extensions = ["lua"],
        ),
    ]

_COMMON_ATTRS = {
    "data": attr.label_list(
        allow_files = True,
        doc = "Files the Lua code reads at run time; find them with require('runfiles').rlocation.",
    ),
    "deps": attr.label_list(
        providers = [LuaInfo],
        doc = "lua_library targets whose modules this target requires.",
    ),
    "srcs": attr.label_list(
        allow_files = [".lua"],
        doc = "Lua modules of this target. Each file becomes one module named after its path.",
    ),
}

_LUA_LIBRARY_ATTRS = _COMMON_ATTRS | {
    "import_prefix": attr.string(
        doc = "Module prefix added after strip_import_prefix, for example 'vendor.inspect'.",
    ),
    "strip_import_prefix": attr.string(
        doc = "Directory removed from module paths. '/x' starts at the repository root, 'x' at the package.",
    ),
}

_LUA_EXECUTABLE_ATTRS = _LUA_LIBRARY_ATTRS | {
    "env": attr.string_dict(
        doc = "Environment variables set when the target runs or is tested; $(execpath) and the other location variables are expanded.",
    ),
    "main": attr.label(
        mandatory = True,
        allow_single_file = [".lua"],
        doc = "The .lua chunk that runs first. It receives the command-line arguments in arg and in ....",
    ),
}

_LUA_TEST_ATTRS = _LUA_EXECUTABLE_ATTRS | {
    "_lcov_merger": attr.label(
        default = configuration_field(fragment = "coverage", name = "output_generator"),
        executable = True,
        cfg = "exec",
        doc = "Coverage output generator that bazel coverage runs after the test.",
    ),
}

_LUA_TOOLCHAINS = [LUA_TOOLCHAIN_TYPE]

def _lua_c_module_impl(ctx):
    """Returns the providers of one lua_c_module."""
    module = ctx.attr.module
    if native_symbol(module) == None:
        fail("%s: '%s' is not a C module name; use letters, digits, '_' and '.'" % (ctx.label, module))
    runfiles = ctx.attr.lib[DefaultInfo].default_runfiles
    return [
        DefaultInfo(runfiles = runfiles),
        LuaInfo(
            modules = depset(),
            native = depset([(module, ctx.attr.lib[CcInfo])]),
            runfiles = runfiles,
        ),
    ]

lua_c_module = rule(
    implementation = _lua_c_module_impl,
    doc = "A Lua module written in C, linked into every Lua program that depends on it.",
    attrs = {
        "lib": attr.label(
            mandatory = True,
            providers = [CcInfo],
            doc = "The cc_library that defines luaopen_<module>, with each '.' of the module written '_'.",
        ),
        "module": attr.string(
            mandatory = True,
            doc = "The name Lua code requires, for example 'system.core'.",
        ),
    },
    provides = [LuaInfo],
)

lua_library = rule(
    implementation = _lua_library_impl,
    doc = "Lua modules other Lua targets can require.",
    attrs = _LUA_LIBRARY_ATTRS,
    provides = [LuaInfo],
    toolchains = _LUA_TOOLCHAINS,
)

lua_binary = rule(
    implementation = _lua_executable_impl,
    doc = "A Lua program that bazel run starts through the shared launcher.",
    attrs = _LUA_EXECUTABLE_ATTRS,
    executable = True,
    fragments = ["cpp"],
    toolchains = _LUA_TOOLCHAINS + use_cc_toolchain(),
)

lua_test = rule(
    implementation = _lua_executable_impl,
    doc = "A Lua test; it passes when main returns or calls os.exit(0).",
    attrs = _LUA_TEST_ATTRS,
    test = True,
    fragments = ["cpp"],
    toolchains = _LUA_TOOLCHAINS + use_cc_toolchain(),
)
