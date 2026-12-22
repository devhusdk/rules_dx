"""Stages one target's own schemas under its package's private import root."""

visibility(["//capnproto/...", "//core/codegen", "//flatbuffers/...", "//thrift/..."])

SCHEMA_INFO_FIELDS = {
    "direct_srcs": "List[File]: schemas owned by this library.",
    "direct_staged": "List[File]: the staged copy of each of direct_srcs, in the same order.",
    "stage_root": "string: exec path of the import root direct_staged lives under.",
    "stage_roots": "depset[string]: import roots of this library and every dependency.",
    "staged": "depset[File]: staged schemas under stage_roots.",
    "transitive_srcs": "depset[File]: schemas of this library and every dependency.",
    "transitive_imports": "depset[struct(path, file, staged)]: every schema an import can reach, with its path from the import root and its staged copy.",
}

def stage_own(ctx, prefix, entries):
    """Symlinks each entry to <package>/<prefix>/<entry.path> and returns struct(root, staged)."""
    staged = []
    for entry in entries:
        link = ctx.actions.declare_file(prefix + "/" + entry.path)
        ctx.actions.symlink(output = link, target_file = entry.file)
        staged.append(link)
    root = "/".join([p for p in [ctx.bin_dir.path, ctx.label.repo_root, ctx.label.package, prefix] if p])
    return struct(root = root, staged = staged)

def check_schema_imports(ctx, kind, schemas):
    """Fails when two different files of the closure of schemas claim one import path."""
    sources = {}
    for entry in depset(transitive = [info.transitive_imports for info in schemas]).to_list():
        seen = sources.setdefault(entry.path, entry.file)
        if seen != entry.file:
            fail(kind + " codegen " + str(ctx.label) + ": two different files claim the import path " + entry.path + ": " + seen.path + " and " + entry.file.path)

def check_schema_outputs(ctx, kind, schemas, output):
    """Returns the closure of schemas by output(import path) and fails when two of them generate one file name."""
    outputs = {}
    for entry in depset(transitive = [info.transitive_imports for info in schemas]).to_list():
        name = output(entry.path)
        seen = outputs.setdefault(name, entry)
        if seen.path != entry.path:
            fail(kind + " codegen " + str(ctx.label) + ": " + seen.path + " and " + entry.path + " both generate " + name + "; rename one")
    return outputs

def stage_schemas(ctx, rule, kind, prefix, resolves, info, implicit_deps = [], **fields):
    """Stages the srcs of a schema library and returns its info: own schemas, their import root and the closure with deps and implicit_deps."""
    direct = ctx.files.srcs
    for f in direct:
        if f.short_path.startswith("../"):
            fail("%s %s: schema %s is in another Bazel repository; cross-repo %s schemas are unsupported because %s resolve from the main workspace root" % (rule, ctx.label, f.short_path, kind, resolves))
    stage = stage_own(ctx, prefix, [struct(path = f.short_path, file = f) for f in direct])
    own = [struct(path = f.short_path, file = f, staged = link) for f, link in zip(direct, stage.staged)]
    deps = implicit_deps + [dep[info] for dep in ctx.attr.deps]
    return info(
        direct_srcs = direct,
        direct_staged = stage.staged,
        stage_root = stage.root,
        stage_roots = depset([stage.root], transitive = [d.stage_roots for d in deps]),
        staged = depset(stage.staged, transitive = [d.staged for d in deps]),
        transitive_srcs = depset(direct, transitive = [d.transitive_srcs for d in deps]),
        transitive_imports = depset(own, transitive = [d.transitive_imports for d in deps]),
        **fields,
    )
