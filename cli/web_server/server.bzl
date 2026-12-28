"""Development server for staged browser applications."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:rlocation.bzl", "rlocation_path")
load("//core/testing:providers.bzl", "display_label")

visibility("public")

JavascriptWebAppInfo = provider(
    doc = "Staged browser application identity for dx web servers and bundlers.",
    fields = {
        "entry": "String: staged entry JavaScript module basename.",
        "entry_file": "File or None: staged entry module, None for bundled trees.",
        "files": "Depset of Files: every staged application file.",
        "index_file": "File or None: staged index.html, None for bundled trees.",
        "snippets": "File or None: staged snippets directory, None for bundled trees.",
        "threads": "Bool: True when the Wasm build needs cross-origin isolation.",
        "wasm": "String: staged Wasm module basename.",
        "wasm_file": "File or None: staged Wasm module, None for bundled trees.",
    },
)

def _index_key(ctx, info):
    """Returns the runfiles key of the index.html that the app serves."""
    if info.index_file != None:
        return rlocation_path(ctx, info.index_file)
    tree = info.files.to_list()[0]
    return rlocation_path(ctx, tree) + "/index.html"

def _javascript_web_server_impl(ctx):
    """Writes the native launcher that serves one staged application."""
    info = ctx.attr.app[JavascriptWebAppInfo]
    if info.threads and not ctx.attr.cross_origin_isolated:
        fail("javascript_web_server " + str(ctx.label) + ": app " +
             display_label(ctx.attr.app.label) +
             " builds threaded Wasm and requires cross_origin_isolated = True")
    args = []
    for name in sorted(ctx.attr.headers.keys()):
        if name == "" or ":" in name:
            fail("javascript_web_server " + str(ctx.label) + ": invalid header name '" +
                 name + "'")
        args.append("--header=" + name + ": " + ctx.attr.headers[name])
    if ctx.attr.cross_origin_isolated:
        args.append("--cross-origin-isolated")
    args += ["--host=" + ctx.attr.host, "--port=" + str(ctx.attr.port)]
    lines = [
        "program=" + rlocation_path(ctx, ctx.executable._server),
        "env_dir=DX_WEB_ROOT\t" + _index_key(ctx, info),
    ] + ["arg=" + arg for arg in args]
    launcher, _, runfiles = write_native_launcher(ctx, "\n".join(lines) + "\n")
    return [DefaultInfo(
        executable = launcher,
        files = depset([launcher]),
        runfiles = runfiles.merge_all([
            ctx.runfiles(files = [ctx.executable._server], transitive_files = info.files),
            ctx.attr.app[DefaultInfo].default_runfiles,
            ctx.attr._server[DefaultInfo].default_runfiles,
        ]),
    )]

javascript_web_server = rule(
    implementation = _javascript_web_server_impl,
    doc = "Serves one staged browser application over loopback.",
    executable = True,
    attrs = {
        "app": attr.label(
            doc = "Staged browser app directory from javascript_web_app to serve.",
            mandatory = True,
            providers = [JavascriptWebAppInfo],
        ),
        "cross_origin_isolated": attr.bool(
            doc = "Serve with cross-origin isolation headers enabled.",
            default = False,
        ),
        "headers": attr.string_dict(doc = "Extra HTTP response headers sent with every response."),
        "host": attr.string(
            doc = "Host address the development server listens on.",
            default = "127.0.0.1",
        ),
        "port": attr.int(doc = "TCP port the development server listens on.", default = 8000),
        "_server": attr.label(
            doc = "The static file server that the launcher starts.",
            default = Label("//cli/web_server:web_server_bin"),
            executable = True,
            cfg = "target",
        ),
    } | NATIVE_LAUNCHER_ATTRS,
)
