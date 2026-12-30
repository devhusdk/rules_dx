"""escript_archive: packs sources, headers, beams and one application with its deps into an escript."""

load(":erl_libs.bzl", "path_join", "relative_to_package")
load(":providers.bzl", "ErlangAppInfo", "flat_deps")

visibility(["//erlang/..."])

_EXEC_TOOLCHAIN_TYPE = Label("//erlang:exec_toolchain_type")

def _add(entries, dest, src):
    if dest in entries:
        fail("Duplicate escript entry {} for {} and {}".format(dest, entries[dest], src))
    entries[dest] = src

def _entry(entry):
    dest, src = entry
    if src.extension == "erl" and dest.endswith(".beam"):
        return "--source={}".format(src.path)
    return "--entry={}={}".format(dest, src.path)

def _escript_archive_impl(ctx):
    entries = {}
    for f in ctx.files.srcs:
        _add(entries, f.basename.removesuffix(".erl") + ".beam", f)
    for f in ctx.files.hdrs + ctx.files.beam:
        _add(entries, f.basename, f)
    if ctx.attr.app:
        for dep in flat_deps([ctx.attr.app]):
            info = dep[ErlangAppInfo]
            for f in info.beam:
                _add(entries, path_join(info.app_name, "ebin") if f.is_directory else path_join(info.app_name, "ebin", f.basename), f)
            for f in info.include + info.priv:
                _add(entries, path_join(info.app_name, relative_to_package(dep.label, f)), f)
    out = ctx.actions.declare_file(ctx.label.name)
    args = ctx.actions.args()
    args.add(ctx.file._driver)
    args.add(out, format = "--out=%s")
    args.add_all(ctx.attr.headers, format_each = "--header=%s")
    args.add_all(entries.items(), map_each = _entry)
    escript = ctx.attr._escript[DefaultInfo].files_to_run
    ctx.actions.run(
        mnemonic = "ErlangEscript",
        progress_message = "Assembling escript %{output}",
        executable = escript,
        arguments = [args],
        inputs = [ctx.file._driver] + entries.values(),
        outputs = [out],
        tools = [escript],
        execution_requirements = {"supports-path-mapping": ""},
        toolchain = _EXEC_TOOLCHAIN_TYPE,
    )
    return [DefaultInfo(executable = out, files = depset([out]))]

escript_archive = rule(
    implementation = _escript_archive_impl,
    doc = "Writes one escript whose archive holds hdrs, beam and the compiled srcs at the top and each application under <app>/.",
    executable = True,
    attrs = {
        "headers": attr.string_list(default = ["shebang", "comment"], doc = "escript:create/2 sections before the archive, as Erlang terms."),
        "srcs": attr.label_list(allow_files = [".erl"], doc = "Erlang sources compiled to the archive top."),
        "hdrs": attr.label_list(allow_files = [".hrl"], doc = "Headers placed at the archive top."),
        "beam": attr.label_list(allow_files = [".beam"], doc = "Compiled modules placed at the archive top."),
        "app": attr.label(providers = [ErlangAppInfo], doc = "The application packed with its deps as <app>/ebin, <app>/include and <app>/priv."),
        "_driver": attr.label(default = Label("//erlang/private:escript_archive.escript"), allow_single_file = True, doc = "Writes the escript."),
        "_escript": attr.label(default = Label("//erlang/private/tools:escript_bin"), cfg = "exec", executable = True, doc = "Runs escripts on the exec OTP."),
    },
    toolchains = [_EXEC_TOOLCHAIN_TYPE],
    provides = [DefaultInfo],
)
