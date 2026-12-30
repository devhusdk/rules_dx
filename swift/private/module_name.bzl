"""The default module name of a swift_library, and the check that one build has each module name once."""

load("@rules_swift//swift:module_name.bzl", "derive_swift_module_name")
load("@rules_swift//swift:providers.bzl", "SwiftBinaryInfo", "SwiftInfo")

visibility(["//swift/private", "//swift/tests/fixtures/module_names"])

SWIFT_RESERVED_NAMES = [
    "Any",
    "Self",
    "Swift",
    "_",
    "as",
    "associatedtype",
    "break",
    "case",
    "catch",
    "class",
    "continue",
    "default",
    "defer",
    "deinit",
    "do",
    "else",
    "enum",
    "extension",
    "fallthrough",
    "false",
    "fileprivate",
    "for",
    "func",
    "guard",
    "if",
    "import",
    "in",
    "init",
    "inout",
    "internal",
    "is",
    "let",
    "nil",
    "operator",
    "precedencegroup",
    "private",
    "protocol",
    "public",
    "repeat",
    "rethrows",
    "return",
    "self",
    "static",
    "struct",
    "subscript",
    "super",
    "switch",
    "throw",
    "throws",
    "true",
    "try",
    "typealias",
    "var",
    "where",
    "while",
]

_SwiftModulesInfo = provider(
    doc = "The modules a target defines, imports or links.",
    fields = {
        "c_parts": "Depset of the (name, label) of each C module that the Swift module of the same name extends.",
        "modules": "Depset of the Swift and C modules.",
    },
)

_LINKED = ["deps", "implementation_deps", "private_deps", "upstream"]

def swift_module_name(name):
    """Returns the module name of a swift_library called name that sets no module_name."""
    return _unreserved(derive_swift_module_name("", name))

def swift_program_module_name(name):
    """Returns the module name of a swift_binary or swift_test called name that sets no module_name."""
    return _unreserved(derive_swift_module_name(native.package_name(), name))

def _unreserved(module):
    return "_" + module if module in SWIFT_RESERVED_NAMES else module

def _swift_infos(target):
    infos = [target[SwiftInfo]] if SwiftInfo in target else []
    return infos + ([target[SwiftBinaryInfo].swift_info] if SwiftBinaryInfo in target else [])

def _owner(module):
    return str(module.label).removesuffix("_upstream")

def _swift_modules_impl(target, ctx):
    linked = []
    for attribute in _LINKED:
        value = getattr(ctx.rule.attr, attribute, None) or []
        linked.extend(value if type(value) == "list" else [value])
    infos = _swift_infos(target)
    imported = [info for dep in linked for info in _swift_infos(dep)]
    c_parts = []
    if "-import-underlying-module" in (getattr(ctx.rule.attr, "copts", None) or []):
        names = [module.name for info in infos for module in info.direct_modules]
        reachable = depset(transitive = [info.transitive_modules for info in imported]).to_list()
        for name in names:
            owners = {_owner(module): True for module in reachable if not module.swift and module.name == name}
            if len(owners) == 1:
                c_parts.extend([(name, owner) for owner in owners])
    children = [dep[_SwiftModulesInfo] for dep in linked if _SwiftModulesInfo in dep]
    return [_SwiftModulesInfo(
        c_parts = depset(c_parts, transitive = [child.c_parts for child in children]),
        modules = depset(transitive = [info.transitive_modules for info in infos + imported] + [child.modules for child in children]),
    )]

swift_modules_aspect = aspect(
    implementation = _swift_modules_impl,
    attr_aspects = _LINKED,
)

def check_swift_module_names(ctx, upstream):
    """Fails when ctx builds with a Swift module and another Swift or C module of the same name."""
    info = upstream[_SwiftModulesInfo]
    c_parts = info.c_parts.to_list()
    swift = {}
    owners = {}
    for module in info.modules.to_list():
        if not module.label:
            continue
        owner = _owner(module)
        if module.swift:
            swift[module.name] = True
        elif (module.name, owner) in c_parts:
            continue
        owners.setdefault(module.name, {})[owner] = True
    for name in swift:
        if len(owners[name]) > 1:
            fail("%s: the Swift module %s is defined by %s; set a different module_name on one of them" % (ctx.label, name, " and ".join(sorted(owners[name]))))
