"""Stages one target's own schemas under its package's private import root."""

visibility(["//capnproto/...", "//core/codegen", "//flatbuffers/...", "//thrift/..."])

def stage_own(ctx, prefix, entries):
    """Symlinks each entry to <package>/<prefix>/<entry.path> and returns struct(root, staged)."""
    staged = []
    for entry in entries:
        link = ctx.actions.declare_file(prefix + "/" + entry.path)
        ctx.actions.symlink(output = link, target_file = entry.file)
        staged.append(link)
    root = "/".join([p for p in [ctx.bin_dir.path, ctx.label.repo_root, ctx.label.package, prefix] if p])
    return struct(root = root, staged = staged)

def check_import_paths(kind, label, entries):
    """Fails when two different files claim one import path."""
    sources = {}
    for entry in entries:
        seen = sources.get(entry.path)
        if seen == None:
            sources[entry.path] = entry.file
        elif seen != entry.file:
            fail(kind + " codegen " + str(label) + ": two different files claim the import path " + entry.path + ": " + seen.path + " and " + entry.file.path)

def check_schema_imports(ctx, kind, schemas):
    """Fails when two different files of the closure of schemas claim one import path."""
    check_import_paths(kind, ctx.label, depset(transitive = [info.transitive_imports for info in schemas]).to_list())

def fail_if_external(ctx, rule, kind, files, resolves):
    """Fails when any of files lives in another Bazel repository."""
    for f in files:
        if f.short_path.startswith("../"):
            fail("%s %s: schema %s is in another Bazel repository; cross-repo %s schemas are unsupported because %s resolve from the main workspace root" % (rule, ctx.label, f.short_path, kind, resolves))

def stage_schemas(ctx, rule, kind, prefix, resolves, info, implicit_deps = [], **fields):
    """Stages the srcs of a schema library and returns its info: own schemas, their import root and the closure with deps and implicit_deps."""
    direct = ctx.files.srcs
    fail_if_external(ctx, rule, kind, direct, resolves)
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
        **fields
    )
