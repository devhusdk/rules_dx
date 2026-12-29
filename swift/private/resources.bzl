"""The resource bundle of a Swift target and the Bundle.module accessor that opens it."""

visibility("private")

_ACCESSOR = """import Foundation

extension Foundation.Bundle {{
    static let module: Foundation.Bundle = {{
        let name = {name}
        let path = {path}
        let entry = {entry}
        let environment = ProcessInfo.processInfo.environment
        var candidates: [String] = []
        if let resources = Foundation.Bundle.main.resourcePath {{
            candidates.append(resources + "/" + name)
        }}
        for root in [environment["RUNFILES_DIR"], environment["TEST_SRCDIR"], CommandLine.arguments[0] + ".runfiles"] {{
            if let root {{
                candidates.append(root + "/" + path)
            }}
        }}
        if let manifest = environment["RUNFILES_MANIFEST_FILE"], let lines = try? String(contentsOfFile: manifest, encoding: .utf8) {{
            let key = path + "/" + entry + " "
            for line in lines.split(separator: "\\n") where line.hasPrefix(key) {{
                candidates.append(String(line.dropFirst(key.count).dropLast(entry.count + 1)))
            }}
        }}
        for candidate in candidates {{
            if let bundle = Foundation.Bundle(path: candidate) {{
                return bundle
            }}
        }}
        fatalError("could not find the resource bundle " + name)
    }}()
}}
"""

def _destination(ctx, file, roots):
    package = ctx.label.package + "/" if ctx.label.package else ""
    short = file.short_path
    if short.startswith("../"):
        short = short[3:].partition("/")[2]
    relative = short.removeprefix(package)
    for root in roots:
        if relative == root or relative.startswith(root + "/"):
            parent = root.rpartition("/")[0]
            return relative.removeprefix(parent + "/") if parent else relative
    directory = file.dirname.rpartition("/")[2]
    return directory + "/" + file.basename if directory.endswith(".lproj") else file.basename

def _swift_resources_impl(ctx):
    name = ctx.attr.bundle
    links = {}
    for file in ctx.files.resources:
        destination = _destination(ctx, file, ctx.attr.copied)
        if destination in links:
            fail("%s: %s and %s are both %s in the resource bundle" % (ctx.label, links[destination].short_path, file.short_path, destination))
        links[destination] = file
    if not links:
        fail("%s: resources match no file" % ctx.label)
    outputs = []
    for destination, file in links.items():
        link = ctx.actions.declare_file(name + "/" + destination)
        ctx.actions.symlink(output = link, target_file = file)
        outputs.append(link)
    entry = links.keys()[0]
    short = outputs[0].short_path
    path = short.removeprefix("../") if short.startswith("../") else ctx.workspace_name + "/" + short
    accessor = ctx.actions.declare_file(ctx.label.name + "/ResourceBundleAccessor.swift")
    ctx.actions.write(accessor, _ACCESSOR.format(
        name = json.encode(name),
        path = json.encode(path.removesuffix("/" + entry)),
        entry = json.encode(entry),
    ))
    return [DefaultInfo(files = depset([accessor]), runfiles = ctx.runfiles(files = outputs))]

_swift_resources = rule(
    implementation = _swift_resources_impl,
    attrs = {
        "resources": attr.label_list(allow_files = True, doc = "Files of the bundle. Each lands at its top, except below a copied root."),
        "copied": attr.string_list(doc = "Files and directories of the package that keep their tree, as SwiftPM's .copy does."),
        "bundle": attr.string(mandatory = True, doc = "Name of the bundle directory."),
    },
)

def swift_resource_kwargs(name, srcs, kwargs, bundle = None):
    """Returns srcs and kwargs with the resource bundle and its accessor in place of `resources`."""
    kwargs = dict(kwargs)
    resources = kwargs.pop("resources", None)
    copied = kwargs.pop("copied_resources", None)
    if resources == None:
        if copied:
            fail("%s: copied_resources needs resources" % name)
        return srcs, kwargs
    target = name + "_resources"
    _swift_resources(
        name = target,
        resources = resources,
        copied = copied,
        bundle = (bundle or name) + ".bundle",
        testonly = kwargs.get("testonly"),
        visibility = ["//visibility:private"],
    )
    kwargs["data"] = (kwargs.get("data") or []) + [":" + target]
    return (srcs or []) + [":" + target], kwargs
