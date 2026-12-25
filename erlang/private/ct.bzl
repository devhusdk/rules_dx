"""ct_test: runs one compiled Common Test suite with ct_run."""

load(":erl_libs.bzl", "path_join")
load(":launch.bzl", "ERLANG_TEST_ATTRS", "erlang_test_launcher", "expand_test_env")
load(":providers.bzl", "ErlangAppInfo")

visibility(["//erlang/..."])

_RUNTIME_TOOLCHAIN_TYPE = Label("//erlang:toolchain_type")

def sanitize_sname(name):
    """Returns `name` with the characters a short node name cannot hold replaced."""
    return name.replace("@", "-").replace(".", "_")

def ct_hooks_args(hooks):
    """Returns the ct_run -ct_hooks arguments for `hooks`, each a module and its options split on spaces."""
    if not hooks:
        return []
    words = ["-ct_hooks"]
    for i, hook in enumerate(hooks):
        if i > 0:
            words.append("and")
        words.extend([word for word in hook.split(" ") if word])
    return words

def _name(ctx):
    return str(ctx.label).removeprefix("@@").removesuffix("_upstream")

def _suite(ctx):
    suites = [f.basename.removesuffix(".beam") for f in ctx.files.compiled_suites if f.basename.endswith("_SUITE.beam")]
    if len(suites) != 1:
        fail("erlang_ct_test {} needs exactly one *_SUITE.erl in srcs, got {}".format(_name(ctx), suites))
    return suites[0]

def _extra_args(ctx):
    words = [word for word in " ".join(ctx.attr.ct_run_extra_args).split(" ") if word]
    if "-logdir" in words:
        fail("erlang_ct_test {} sets -logdir in ct_run_extra_args. Remove it: the test reads its result from the default log directory.".format(_name(ctx)))
    return words

def _ct_test_impl(ctx):
    package = ctx.label.package
    flags = [
        "--package=" + package,
        "--suite=" + _suite(ctx),
        "--sharding=" + ctx.attr.sharding_method,
        "--cover_app=" + ctx.attr.app[ErlangAppInfo].app_name,
    ]
    if ctx.attr.auto_sname:
        flags.append("--sname=" + sanitize_sname("ct-{}-{}".format(package.rpartition("/")[2], ctx.label.name)))
    flags.extend(expand_test_env(ctx))
    flags.extend(["--arg=" + word for word in ct_hooks_args(ctx.attr.ct_hooks)])
    flags.extend(["--arg=" + word for word in _extra_args(ctx)])
    suites = ctx.runfiles(symlinks = {path_join(package, "test", f.basename): f for f in ctx.files.compiled_suites})
    return [erlang_test_launcher(ctx, "ct", flags, ctx.files.data, [suites])]

ct_test = rule(
    implementation = _ct_test_impl,
    doc = "Runs one Common Test suite from its package with ct_run, with app and deps on ERL_LIBS. The compiled modules are in test/ of its runfiles, next to the <suite>_data directories.",
    test = True,
    attrs = dict(ERLANG_TEST_ATTRS, **{
        "ct_hooks": attr.string_list(doc = "Common Test hooks ct_run installs, each a hook module and its options, split on spaces."),
        "ct_run_extra_args": attr.string_list(doc = "ct_run arguments after the others, split on spaces. -logdir is refused."),
        "auto_sname": attr.bool(doc = "Start the node hidden with a short name derived from the label."),
        "sharding_method": attr.string(default = "group", values = ["group", "case"], doc = "With shard_count, run one top-level group path or one case per shard."),
    }),
    toolchains = [_RUNTIME_TOOLCHAIN_TYPE],
)
