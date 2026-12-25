"""Stages one target's own schemas under its package's private import root."""

visibility(["//capnproto/...", "//core/codegen", "//flatbuffers/...", "//thrift/..."])

SCHEMA_INFO_FIELDS = {
    "direct_deps": "List[string]: labels of the schema libraries named in deps.",
    "direct_srcs": "List[File]: schemas owned by this library.",
    "direct_imports": "List[struct(path, file, staged)]: the entry of transitive_imports of each of direct_srcs, in the same order.",
    "staged": "depset[File]: the staged copies of transitive_imports.",
    "transitive_srcs": "depset[File]: schemas of this library and every dependency.",
    "transitive_imports": "depset[struct(path, file, staged)]: every schema an import can reach, with its path from the import root and its staged copy.",
}

def schema_root(entry):
    """Returns the import root of an entry of transitive_imports: the path of its staged copy less its import path."""
    return entry.staged.path.removesuffix("/" + entry.path)

def schema_exec_line(entry):
    """Returns the resolve line that names the staged copy of an entry of transitive_imports by its import path."""
    return entry.path + "\t" + entry.staged.path

def schema_out_dir(output):
    """Returns the directory a compiler writes output to: a tree artifact itself, or the directory of a file."""
    return output.path if output.is_directory else output.dirname

def stage_own(ctx, prefix, entries):
    """Symlinks each struct(path, file) to <package>/<prefix>/<path> and returns the entries of transitive_imports."""
    staged = []
    for entry in entries:
        link = ctx.actions.declare_file(prefix + "/" + entry.path)
        ctx.actions.symlink(output = link, target_file = entry.file)
        staged.append(struct(path = entry.path, file = entry.file, staged = link))
    return staged

def check_schema_imports(ctx, kind, schemas):
    """Fails when two different files of the closure of schemas claim one import path."""
    sources = {}
    for entry in depset(transitive = [info.transitive_imports for info in schemas]).to_list():
        seen = sources.setdefault(entry.path, entry.file)
        if seen != entry.file:
            fail(kind + " codegen " + str(ctx.label) + ": two different files claim the import path " + entry.path + ": " + seen.path + " and " + entry.file.path)

def check_schema_outputs(ctx, kind, schemas, output):
    """Fails when two schemas of the closure of schemas generate one file name, output(import path)."""
    outputs = {}
    for entry in depset(transitive = [info.transitive_imports for info in schemas]).to_list():
        name = output(entry.path)
        seen = outputs.setdefault(name, entry)
        if seen.path != entry.path:
            fail(kind + " codegen " + str(ctx.label) + ": " + seen.path + " and " + entry.path + " both generate " + name + "; rename one")

def stage_schemas(ctx, rule, kind, prefix, resolves, info, implicit_deps = []):
    """Stages the srcs of a schema library and returns its info: own schemas and the closure with deps and implicit_deps, each with its staged copy."""
    direct = ctx.files.srcs
    for f in direct:
        if f.short_path.startswith("../"):
            fail("%s %s: schema %s is in another Bazel repository; cross-repo %s schemas are unsupported because %s resolve from the main workspace root" % (rule, ctx.label, f.short_path, kind, resolves))
    own = stage_own(ctx, prefix, [struct(path = f.short_path, file = f) for f in direct])
    deps = implicit_deps + [dep[info] for dep in ctx.attr.deps]
    return info(
        direct_deps = [str(dep.label) for dep in ctx.attr.deps],
        direct_srcs = direct,
        direct_imports = own,
        staged = depset([entry.staged for entry in own], transitive = [d.staged for d in deps]),
        transitive_srcs = depset(direct, transitive = [d.transitive_srcs for d in deps]),
        transitive_imports = depset(own, transitive = [d.transitive_imports for d in deps]),
    )
