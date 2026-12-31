"""Shared argument handling for the fuzz and bench macros."""

load("//core:wrapper.bzl", "dx_public_tag", "dx_testonly_rejection", "dx_upstream_tags")

visibility(["//apple/...", "//cc/...", "//core/...", "//csharp/...", "//cuda/...", "//d/...", "//dart/...", "//elixir/...", "//erlang/...", "//flutter/...", "//fortran/...", "//fsharp/...", "//go/...", "//haskell/...", "//java/...", "//javascript/...", "//julia/...", "//lua/...", "//ocaml/...", "//perl/...", "//php/...", "//powershell/...", "//python/...", "//rego/...", "//ruby/...", "//rust/...", "//swift/...", "//typescript/...", "//zig/..."])

DEFAULT_SIZE = "small"

_TEST_KWARGS = ("size", "timeout", "env", "args", "flaky", "shard_count", "target_compatible_with", "data", "local", "env_inherit")
_RUNNER_KWARGS = ("args", "env", "target_compatible_with")
_SHARED_KWARGS = ("deprecation", "exec_compatible_with", "exec_group_compatible_with", "exec_properties", "target_compatible_with", "toolchains")

def split_test_kwargs(kwargs, keys = _TEST_KWARGS):
    """Splits kwargs into build and run parts. deprecation, the exec attributes, target_compatible_with and toolchains are in both."""
    rejection = dx_testonly_rejection(kwargs)
    if rejection != None:
        fail(rejection)
    build = {key: value for key, value in kwargs.items() if key in _SHARED_KWARGS or key not in keys + ("tags", "testonly")}
    run = {key: value for key, value in kwargs.items() if key in _SHARED_KWARGS or key in keys}
    return build, run

def split_runner_kwargs(kwargs):
    """Like split_test_kwargs for a visible target that is not a test rule."""
    return split_test_kwargs(kwargs, _RUNNER_KWARGS)

def with_default_size(run):
    """Returns `run` with the shared default test size."""
    return dict(run, size = run.get("size", DEFAULT_SIZE))

def merge_tags(tags, *extra):
    """Returns `tags` followed by each of `extra` that is not already there."""
    out = list(tags or [])
    for tag in extra:
        if tag not in out:
            out.append(tag)
    return out

def dx_public_tags(name, tags):
    """Returns the tags of a private binary whose check targets dx also selects by the public name."""
    return merge_tags(tags, dx_public_tag(name))

def dx_bench_lib(name, lib_rule, tags):
    """Declares the private <name>_dx_bench harness library with `lib_rule` and returns its label."""
    lib = name + "_dx_bench"
    lib_rule(
        name = lib,
        testonly = True,
        tags = dx_upstream_tags(tags),
        visibility = ["//visibility:private"],
    )
    return ":" + lib

def dx_lib_bench_test(name, lib_rule, test, kwargs, tags = None, deps_attr = "deps"):
    """Declares the `test` that dx bench runs, with the harness library of `lib_rule` added to its `deps_attr`."""
    deps = (kwargs.get(deps_attr) or []) + [dx_bench_lib(name, lib_rule, tags)]
    test(
        name = name,
        tags = merge_tags(tags, "dx-bench"),
        **with_default_size(kwargs | {deps_attr: deps}),
    )

def dx_bench_test(
        name,
        binary_rule,
        runner,
        kwargs,
        tags = None,
        visibility = None,
        binary_kwargs = None,
        build_defaults = None,
        extra_deps = None,
        compatible_with = None,
        runner_kwargs = None,
        pass_binary = False,
        argv = None,
        runner_tags = None):
    """Declares a private <name>_bin and the visible bench test that dx bench runs."""
    binary = name + "_bin"
    build, run = split_test_kwargs(kwargs)
    run = with_default_size(run)
    build = dict(build_defaults or {}) | build | dict(binary_kwargs or {})
    if extra_deps:
        build["deps"] = build.get("deps", []) + extra_deps
    if compatible_with:
        run["target_compatible_with"] = (run.get("target_compatible_with") or []) + compatible_with
    binary_rule(
        name = binary,
        visibility = ["//visibility:private"],
        testonly = True,
        tags = dx_public_tags(name, tags),
        **build,
    )
    args = (["$(rootpath :" + binary + ")"] if pass_binary else []) + (argv or []) + run.pop("args", [])
    if args:
        run["args"] = args
    runner(
        name = name,
        data = run.pop("data", []) + [":" + binary],
        tags = merge_tags(tags, *((runner_tags or []) + ["dx-bench"])),
        testonly = True,
        visibility = visibility,
        **(dict(runner_kwargs or {}) | run),
    )
