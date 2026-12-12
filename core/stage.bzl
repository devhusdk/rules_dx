"""Stages one target's own schemas under its package's private import root."""

visibility(["//capnproto/...", "//flatbuffers/...", "//thrift/..."])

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

def fail_if_external(ctx, rule, kind, files, resolves):
    """Fails when any of files lives in another Bazel repository."""
    for f in files:
        if f.short_path.startswith("../"):
            fail("%s %s: schema %s is in another Bazel repository; cross-repo %s schemas are unsupported because %s resolve from the main workspace root" % (rule, ctx.label, f.short_path, kind, resolves))
