"""Lays out Erlang applications as an ERL_LIBS directory."""

load("//core:rlocation.bzl", "runfiles_path")
load(":providers.bzl", "ErlangAppInfo", "flat_deps")

visibility(["//elixir/private", "//erlang/private/quality"])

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

def erl_libs_root(ctx, files, root):
    """Returns the ERL_LIBS root at `root` below this target's package, which holds `files`."""
    return struct(file = files[0], path = path_join(ctx.label.workspace_root, ctx.label.package, root))

def erl_libs_root_path(root):
    """Returns the execution path of one ERL_LIBS root, for Args.map_each."""
    return root.file.root.path + "/" + root.path

def compile_erl_libs(ctx, app_file, priv, deps, name = None):
    """Returns erl_libs_roots of `deps` with a root of its own for the app being compiled, so its code finds its priv files, and the .app file in that root."""
    root = "dx_erl_libs/" + (name or ctx.label.name)
    app_name = app_file.basename.removesuffix(".app")
    files = _link_app(ctx, ctx.label, app_name, [], [app_file], priv, path_join(root, app_name))
    apps = erl_libs_roots(flat_deps(deps))
    return struct(
        app_file = files[0],
        roots = [erl_libs_root(ctx, files, root)] + apps.roots,
        files = depset(files, transitive = [apps.files]),
    )

def distinct(items):
    """Returns the items without repeats, in their first order."""
    return {item: None for item in items}.keys()

def app_providers(ctx, app_name, beam, include = [], priv = [], extra_apps = [], license_files = [], srcs = [], deps = [], name = None, priv_targets = []):
    """Links this app once into its own ERL_LIBS root, which every compile that depends on it shares, and returns its ErlangAppInfo and DefaultInfo."""
    root = "dx_erl_libs/" + (name or ctx.label.name)
    files = _link_app(ctx, ctx.label, app_name, include, beam, priv, path_join(root, app_name))
    short_root = path_join(ctx.label.workspace_root.replace("external/", "../", 1), ctx.label.package, root)
    return [
        ErlangAppInfo(
            app_name = app_name,
            extra_apps = extra_apps,
            include = include,
            beam = beam,
            beams = depset([f for f in beam if f.is_directory or f.extension == "beam"]),
            priv = priv,
            license_files = license_files,
            srcs = srcs,
            deps = flat_deps(deps),
            lib_root = erl_libs_root(ctx, files, root) if files else None,
            lib_runfiles_root = runfiles_path(ctx.workspace_name, short_root) if files else "",
            lib = depset(files),
        ),
        DefaultInfo(
            files = depset(beam),
            runfiles = ctx.runfiles(beam + priv).merge_all([target[DefaultInfo].default_runfiles for target in deps + priv_targets]),
        ),
    ]

def app_with_deps(app, deps):
    """Returns `app` as a dict of its ErlangAppInfo and DefaultInfo, with `deps` as the applications it needs."""
    info = app[ErlangAppInfo]
    return {
        ErlangAppInfo: ErlangAppInfo(
            app_name = info.app_name,
            extra_apps = info.extra_apps,
            include = info.include,
            beam = info.beam,
            beams = info.beams,
            priv = info.priv,
            license_files = info.license_files,
            srcs = info.srcs,
            deps = flat_deps(deps),
            lib_root = info.lib_root,
            lib_runfiles_root = info.lib_runfiles_root,
            lib = info.lib,
        ),
        DefaultInfo: DefaultInfo(
            files = app[DefaultInfo].files,
            runfiles = app[DefaultInfo].default_runfiles.merge_all([dep[DefaultInfo].default_runfiles for dep in deps]),
        ),
    }

def erl_libs_roots(apps):
    """Returns the ERL_LIBS roots of the `apps` that have files, as `roots` for actions and `runfiles_roots` below the runfiles root for tests, and the depset of their files."""
    infos = [app[ErlangAppInfo] for app in apps]
    return struct(
        roots = [info.lib_root for info in infos if info.lib_root],
        runfiles_roots = [info.lib_runfiles_root for info in infos if info.lib_root],
        files = depset(transitive = [info.lib for info in infos]),
    )
