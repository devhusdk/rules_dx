"""eunit_test: runs EUnit on the modules of one application and of its compiled test modules."""

load(":launch.bzl", "ERLANG_TEST_ATTRS", "erlang_test_launcher", "expand_test_env", "package_relative_dirnames")
load(":providers.bzl", "ErlangAppInfo")

visibility(["//erlang/..."])

_RUNTIME_TOOLCHAIN_TYPE = Label("//erlang:toolchain_type")

_TESTS = "_tests"

def eunit_modules(beams):
    """Returns the modules EUnit is told to test: all but each <module>_tests whose <module> is there, which EUnit adds to it."""
    modules = [beam.removesuffix(".beam") for beam in beams]
    return [module for module in modules if not module.endswith(_TESTS) or module.removesuffix(_TESTS) not in modules]

def _eunit_test_impl(ctx):
    beams = [f for f in ctx.attr.app[ErlangAppInfo].beam if f.extension == "beam"] + ctx.files.compiled_suites
    package = ctx.label.package
    flags = ["--package=" + package, "--opts=" + ",".join(ctx.attr.eunit_opts)]
    flags.extend(["--module=" + module for module in eunit_modules([f.basename for f in beams])])
    flags.extend(["--pa=" + d for d in package_relative_dirnames(package, ctx.files.compiled_suites)])
    flags.extend(expand_test_env(ctx))
    flags.extend(["--arg=" + word for word in " ".join(ctx.attr.erl_extra_args).split(" ") if word])
    return [erlang_test_launcher(ctx, "eunit", flags, ctx.files.compiled_suites + ctx.files.data)]

eunit_test = rule(
    implementation = _eunit_test_impl,
    doc = "Runs eunit:test/2 in erl from the package, on the modules of app and compiled_suites.",
    test = True,
    attrs = dict(ERLANG_TEST_ATTRS, **{
        "eunit_opts": attr.string_list(doc = "eunit:test/2 options as Erlang terms."),
        "erl_extra_args": attr.string_list(doc = "erl arguments before -eval, split on spaces."),
    }),
    toolchains = [_RUNTIME_TOOLCHAIN_TYPE],
)
