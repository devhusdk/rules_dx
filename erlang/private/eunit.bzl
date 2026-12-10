"""eunit_test: runs EUnit on the modules of one application or on named modules."""

load(":erl_libs.bzl", "erl_libs_contents", "path_join")
load(":launch.bzl", "ERLANG_TEST_ATTRS", "cover_dir_flags", "erlang_test_launcher", "expand_test_env", "package_relative_dirnames")
load(":providers.bzl", "ErlangAppInfo")

visibility(["//erlang/..."])

_RUNTIME_TOOLCHAIN_TYPE = Label("//erlang:toolchain_type")

def _module(f):
    return f.basename.removesuffix(".beam")

def _eunit_test_impl(ctx):
    target = ctx.attr.target
    if (target == None) == (ctx.attr.eunit_mods == []):
        fail("{}: set exactly one of target and eunit_mods".format(ctx.label))
    candidates = list(ctx.attr.deps)
    mods = list(ctx.attr.eunit_mods)
    if target != None:
        info = target[ErlangAppInfo]
        candidates += info.deps + [target]
        beams = [f for f in info.beam if f.extension == "beam"] + ctx.files.compiled_suites
        mods += [_module(f) for f in beams if not _module(f).endswith("_tests")]
    deps = []
    seen = {}
    for dep in candidates:
        name = dep[ErlangAppInfo].app_name
        if name not in seen:
            seen[name] = True
            deps.append(dep)
    package = ctx.label.package
    erl_libs_dir = ctx.label.name + "_deps"
    erl_libs = erl_libs_contents(ctx, deps, erl_libs_dir)
    flags = ["--package=" + package, "--opts=" + ",".join(ctx.attr.eunit_opts)]
    if erl_libs:
        flags.append("--erl_libs=" + path_join(package, erl_libs_dir))
    flags.extend(["--module=" + m for m in mods])
    flags.extend(["--pa=" + d for d in package_relative_dirnames(package, ctx.files.compiled_suites)])
    flags.extend(expand_test_env(ctx))
    flags.extend(cover_dir_flags(ctx, deps, erl_libs_dir))
    flags.extend(["--arg=" + word for word in " ".join(ctx.attr.erl_extra_args).split(" ") if word])
    runfiles = [target[DefaultInfo].default_runfiles] if target != None else []
    return [erlang_test_launcher(ctx, "eunit", flags, ctx.files.compiled_suites + ctx.files.data + erl_libs, runfiles)]

eunit_test = rule(
    implementation = _eunit_test_impl,
    doc = "Runs eunit:test/2 in erl from the package, on the modules of target or on eunit_mods.",
    test = True,
    attrs = dict(ERLANG_TEST_ATTRS, **{
        "target": attr.label(providers = [ErlangAppInfo], doc = "The application whose modules, and those of compiled_suites, are tested; *_tests modules are left to eunit."),
        "eunit_mods": attr.string_list(doc = "Modules to test when there is no target."),
        "eunit_opts": attr.string_list(doc = "eunit:test/2 options as Erlang terms."),
        "erl_extra_args": attr.string_list(doc = "erl arguments before -eval, split on spaces."),
    }),
    toolchains = [_RUNTIME_TOOLCHAIN_TYPE],
)
