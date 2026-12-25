"""The default module name of a swift_library, and the check that one build has each module name once."""

load("@rules_swift//swift:module_name.bzl", "derive_swift_module_name")
load("@rules_swift//swift:providers.bzl", "SwiftBinaryInfo", "SwiftInfo")

visibility(["//swift/private", "//swift/tests/fixtures/module_names"])

_SwiftModulesInfo = provider(
    doc = "The Swift modules a target defines or can import.",
    fields = {"labels": "Dict from module name to the labels that define it."},
)

def swift_module_name(name):
    """Returns the module name of a swift_library called name that sets no module_name."""
    return derive_swift_module_name("", name)

def _swift_modules_impl(target, ctx):
    infos = []
    for attribute in ["deps", "private_deps"]:
        for dep in getattr(ctx.rule.attr, attribute, []):
            if SwiftInfo in dep:
                infos.append(dep[SwiftInfo])
            if SwiftBinaryInfo in dep:
                infos.append(dep[SwiftBinaryInfo].swift_info)
    imported = depset(transitive = [info.transitive_modules for info in infos]).to_list()
    labels = {}
    for module in target[SwiftInfo].direct_modules + [m for m in imported if m.swift]:
        if module.label:
            owner = str(module.label).removesuffix("_upstream")
            owners = labels.setdefault(module.name, [])
            if owner not in owners:
                owners.append(owner)
    return [_SwiftModulesInfo(labels = labels)]

swift_modules_aspect = aspect(implementation = _swift_modules_impl)

def check_swift_module_names(ctx, upstream):
    """Fails when two targets that ctx builds with define the same Swift module."""
    for name, labels in upstream[_SwiftModulesInfo].labels.items():
        if len(labels) > 1:
            fail("%s: the Swift module %s is defined by %s; set a different module_name on one of them" % (ctx.label, name, " and ".join(sorted(labels))))
