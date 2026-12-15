"""Lays out Erlang applications as an ERL_LIBS directory."""

load(":providers.bzl", "ErlangAppInfo")

def path_join(*parts):
    """Joins the non-empty parts with `/`."""
    return "/".join([part for part in parts if part != ""])

def relative_to_package(label, f):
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

def _link_app(ctx, label, app_name, include, beam, priv, app_dir):
    """Links one app's headers, beams and priv files at `app_dir`/{include,ebin,priv}; `label` owns the source paths."""
    files = []
    for header in include:
        files.append(_link(ctx, header, path_join(app_dir, relative_to_package(label, header))))
    for f in beam:
        if f.is_directory:
            if len(beam) != 1:
                fail("{}: an app lists either .beam files or one ebin directory, got {}".format(app_name, beam))
            files.append(_link(ctx, f, path_join(app_dir, "ebin")))
        else:
            files.append(_link(ctx, f, path_join(app_dir, "ebin", f.basename)))
    for f in priv:
        if f.is_directory:
            files.append(_link(ctx, f, path_join(app_dir, "priv")))
        else:
            files.append(_link(ctx, f, path_join(app_dir, relative_to_package(label, f))))
    return files

def erl_libs_contents(ctx, deps, dir, headers = False):
    """Returns the files of `dir`/<app>/{include,ebin,priv} for each app in `deps`, linked from the apps' outputs."""
    files = []
    for dep in deps:
        info = dep[ErlangAppInfo]
        files.extend(_link_app(ctx, dep.label, info.app_name, info.include if headers else [], info.beam, info.priv, path_join(dir, info.app_name)))
    return files

def app_lib(ctx, app_name, include, beam, priv):
    """Links this app once into its own ERL_LIBS root, which every compile that depends on it shares.

    Returns the ErlangAppInfo lib_root and lib values. A compile used to link
    every dependency's files into a tree of its own, so the links grew with the
    square of the application graph; ERL_LIBS takes a list of roots instead.
    """
    root = "dx_erl_libs/" + ctx.label.name
    files = _link_app(ctx, ctx.label, app_name, include, beam, priv, path_join(root, app_name))
    if not files:
        return struct(lib_root = "", lib = depset())
    return struct(lib_root = path_join(ctx.bin_dir.path, ctx.label.workspace_root, ctx.label.package, root), lib = depset(files))

def erl_libs_roots(apps):
    """Returns the ERL_LIBS roots of `apps`, one per application, and the depset of their files."""
    infos = [app[ErlangAppInfo] for app in apps]
    return struct(
        roots = [info.lib_root for info in infos if info.lib_root],
        files = depset(transitive = [info.lib for info in infos]),
    )
