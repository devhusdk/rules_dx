"""The rocks hub: one repository whose packages are built from the lock."""

load("//core:pins.bzl", "list_literal", "lock_extension")

visibility(["//lua", "//lua/tests"])

_LUA_DEFS = str(Label("//lua:defs.bzl"))
_CC_LIBRARY = str(Label("@rules_cc//cc:cc_library.bzl"))
_LIBLUA = str(Label("@lua//:liblua"))
_SYSTEM_LABELS = {
    "linux": str(Label("@platforms//os:linux")),
    "macos": str(Label("@platforms//os:macos")),
    "windows": str(Label("@platforms//os:windows")),
}

def _root(modules):
    module, path = sorted(modules.items())[0]
    return path[:len(path) - len(module.replace(".", "/") + ".lua")].rstrip("/")

def _by_system(values):
    return "select({%s})" % ", ".join([
        '"%s": %s' % (_SYSTEM_LABELS[system], list_literal(values[system]))
        for system in sorted(_SYSTEM_LABELS)
    ])

def _field(systems, key, render = lambda value: value):
    return _by_system({
        system: [render(value) for value in systems.get(system, {}).get(key, [])]
        for system in _SYSTEM_LABELS
    })

def _link_option(system, library):
    return library + ".lib" if system == "windows" else "-l" + library

def _c_module(module, systems):
    library = module + "_cc"
    linkopts = _by_system({
        system: [_link_option(system, name) for name in systems.get(system, {}).get("libraries", [])]
        for system in _SYSTEM_LABELS
    })
    return [
        "cc_library(",
        '    name = "%s",' % library,
        '    srcs = glob(["**/*.h"], allow_empty = True) + %s,' % _field(systems, "sources"),
        '    textual_hdrs = glob(["**/*.c", "**/*.inc"], allow_empty = True),',
        "    includes = %s," % _field(systems, "incdirs"),
        "    linkopts = %s," % linkopts,
        "    local_defines = %s," % _field(systems, "defines"),
        '    deps = ["%s"],' % _LIBLUA,
        ")",
        "",
        "lua_c_module(",
        '    name = "%s",' % (module + "_c"),
        '    lib = ":%s",' % library,
        '    module = "%s",' % module,
        ")",
        "",
    ]

def build_file(package):
    """Returns the BUILD file text of a decoded lock package."""
    name = package["name"]
    modules = package["extra"]["lua_modules"]
    natives = package["extra"].get("c_modules", {})
    deps = list_literal(["//" + dep for dep in package.get("deps", [])])
    loads = []
    targets = []
    if natives:
        loads = [
            'load("%s", "cc_library")' % _CC_LIBRARY,
            'load("%s", "lua_c_module", "lua_library")' % _LUA_DEFS,
        ]
        for module, systems in sorted(natives.items()):
            targets.extend(_c_module(module, systems))
        deps += " + " + _by_system({
            system: [":%s_c" % module for module, systems in sorted(natives.items()) if system in systems]
            for system in _SYSTEM_LABELS
        })
    else:
        loads = ['load("%s", "lua_library")' % _LUA_DEFS]
    attrs = [
        '    name = "%s",' % name,
        "    srcs = %s," % list_literal(sorted(modules.values())),
    ]
    if modules:
        attrs.append('    strip_import_prefix = "/%s",' % "/".join([part for part in [name, _root(modules)] if part]))
    return "\n".join(loads + [""] + targets + ["lua_library("] + attrs + [
        "    deps = %s," % deps,
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ])

def luarocks_problems(lock):
    """Returns why a decoded dx lock that `lock_problems` accepts is not a luarocks lock: one message per problem, empty when it is."""
    problems = []
    if lock.get("ecosystem") != "luarocks":
        problems.append("has ecosystem %r, not luarocks" % lock.get("ecosystem"))
    for package in lock["packages"]:
        name = package["name"]
        extra = package.get("extra", {})
        modules = extra.get("lua_modules") if type(extra) == "dict" else None
        natives = extra.get("c_modules", {}) if type(extra) == "dict" else {}
        if type(modules) != "dict" or not (modules or natives):
            problems.append("package %s has no lua_modules object" % name)
            continue
        for module, path in sorted(modules.items()):
            if type(path) != "string" or not ("/" + path).endswith("/" + module.replace(".", "/") + ".lua"):
                problems.append("package %s module %s has path %r, which does not end in %s.lua" % (name, module, path, module.replace(".", "/")))
    return problems

luarocks = lock_extension("luarocks", build_file, luarocks_problems)
