"""ct_test: runs one compiled Common Test suite with ct_run."""

load(":erl_libs.bzl", "erl_libs_contents", "path_join")
load(":launch.bzl", "ERLANG_TEST_ATTRS", "cover_dir_flags", "erlang_test_launcher", "expand_test_env", "package_relative_dirnames")
load(":providers.bzl", "flat_deps")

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

def _ct_test_impl(ctx):
    package = ctx.label.package
    erl_libs_dir = ctx.label.name + "_deps"
    deps = flat_deps(ctx.attr.deps)
    erl_libs = erl_libs_contents(ctx, deps, erl_libs_dir)
    flags = [
        "--package=" + package,
        "--erl_libs=" + path_join(package, erl_libs_dir),
        "--suite=" + ctx.attr.suite_name,
        "--sharding=" + ctx.attr.sharding_method,
        "--cover_app=" + (ctx.attr.app_name or package.rpartition("/")[2]),
    ]
    flags.extend(["--pa=" + d for d in package_relative_dirnames(package, ctx.files.compiled_suites) if d != "test"])
    if ctx.attr.auto_sname:
        flags.append("--sname=" + sanitize_sname("ct-{}-{}".format(package.rpartition("/")[2], ctx.label.name)))
    flags.extend(expand_test_env(ctx))
    flags.extend(cover_dir_flags(ctx, deps, erl_libs_dir))
    flags.extend(["--arg=" + word for word in ct_hooks_args(ctx.attr.ct_hooks)])
    flags.extend(["--arg=" + word for word in " ".join(ctx.attr.ct_run_extra_args).split(" ") if word])
    return [erlang_test_launcher(ctx, "ct", flags, ctx.files.compiled_suites + ctx.files.data + erl_libs)]

ct_test = rule(
    implementation = _ct_test_impl,
    doc = "Runs one Common Test suite from its package with ct_run, with deps on ERL_LIBS.",
    test = True,
    attrs = dict(ERLANG_TEST_ATTRS, **{
        "suite_name": attr.string(mandatory = True, doc = "The suite module."),
        "app_name": attr.string(doc = "The application cover analyses; defaults to the last package segment."),
        "ct_hooks": attr.string_list(doc = "Common Test hooks ct_run installs, each a hook module and its options, split on spaces."),
        "ct_run_extra_args": attr.string_list(doc = "ct_run arguments after the others, split on spaces."),
        "auto_sname": attr.bool(doc = "Start the node hidden with a short name derived from the label."),
        "sharding_method": attr.string(default = "group", values = ["group", "case"], doc = "With shard_count, run one top-level group path or one case per shard."),
    }),
    toolchains = [_RUNTIME_TOOLCHAIN_TYPE],
)
