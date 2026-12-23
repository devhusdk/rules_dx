"""Strict deletion of fetched files that nothing reads; kept apart from //core:fetch.bzl so a change here does not re-key every fetch."""

visibility("//...")

def unshipped_error(rctx, paths):
    """Returns the error for paths the fetched archive does not hold, or ""."""
    missing = [path for path in paths if not rctx.path(path).exists]
    return "{} archive does not ship {}".format(rctx.name, ", ".join(missing)) if missing else ""

def drop_paths(rctx, paths, required = []):
    """Deletes paths, and fails first when the archive lacks one of them or of required, so a version bump that renames a file cannot ship it again."""
    error = unshipped_error(rctx, required + paths)
    if error:
        fail(error)
    for path in paths:
        rctx.delete(path)
