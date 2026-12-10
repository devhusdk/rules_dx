"""Lays out Erlang applications as an ERL_LIBS directory."""

load(":providers.bzl", "ErlangAppInfo")

def path_join(*parts):
    """Joins the non-empty parts with `/`."""
    return "/".join([part for part in parts if part != ""])

def _relative_to_package(label, f):
    """Returns the path of `f` below the package of `label`."""
    root = label.workspace_root.replace("external/", "../", 1) if label.workspace_root else ""
    base = path_join(root, label.package)
    return f.short_path.removeprefix(base + "/") if base else f.short_path

def _link(ctx, source, path):
    """Links `source` at `path` below this target's package."""
    if source.is_directory:
        out = ctx.actions.declare_directory(path)
    else:
        out = ctx.actions.declare_file(path)
    ctx.actions.symlink(output = out, target_file = source)
    return out

def erl_libs_contents(ctx, deps, dir, headers = False):
    """Returns the files of `dir`/<app>/{include,ebin,priv} for each app in `deps`, linked from the apps' outputs."""
    files = []
    for dep in deps:
        info = dep[ErlangAppInfo]
        app_dir = path_join(dir, info.app_name)
        if headers:
            for header in info.include:
                files.append(_link(ctx, header, path_join(app_dir, _relative_to_package(dep.label, header))))
        for beam in info.beam:
            if beam.is_directory:
                if len(info.beam) != 1:
                    fail("{}: an app lists either .beam files or one ebin directory, got {}".format(info.app_name, info.beam))
                files.append(_link(ctx, beam, path_join(app_dir, "ebin")))
            else:
                files.append(_link(ctx, beam, path_join(app_dir, "ebin", beam.basename)))
        for priv in info.priv:
            if priv.is_directory:
                files.append(_link(ctx, priv, path_join(app_dir, "priv")))
            else:
                files.append(_link(ctx, priv, path_join(app_dir, _relative_to_package(dep.label, priv))))
    return files
