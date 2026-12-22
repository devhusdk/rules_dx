"""Fake upstream rules and forwarders for the shared wrapper forward check self-test."""

load("//core:conformance.bzl", "dx_wrapper_contract_tests", "dx_wrapper_forward_observations", "dx_wrapper_forward_subject")
load("//core:platform_key.bzl", "exe_name")
load("//core:wrapper.bzl", "DX_UPSTREAM_TAG", "dx_binary_forward_kwargs", "dx_executable_forward_rule", "dx_forward_spec", "dx_forwarded_test_kwargs", "dx_language_spec", "dx_library_forward_rule", "dx_merge_run_environment", "dx_symlink_default_info", "dx_upstream", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")

def _fake_upstream_impl(ctx):
    providers = [coverage_common.instrumented_files_info(ctx, source_attributes = ["srcs"])]
    if not ctx.attr._executable:
        return [DefaultInfo(files = depset(ctx.files.srcs), runfiles = ctx.runfiles(files = ctx.files.srcs))] + providers
    providers.append(RunEnvironmentInfo(environment = ctx.attr.run_env, inherited_environment = ctx.attr.run_env_inherit))
    program = ctx.executable._program
    exe = ctx.actions.declare_file(exe_name(ctx.label.name + "_exe", program.extension == "exe"))
    ctx.actions.symlink(output = exe, target_file = program, is_executable = True)
    return [DefaultInfo(
        executable = exe,
        files = depset([exe]),
        runfiles = ctx.runfiles(files = [exe] + ctx.files.srcs).merge(ctx.attr._program[DefaultInfo].default_runfiles),
    )] + providers

def _fake_attrs(executable):
    attrs = {
        "run_env": attr.string_dict(),
        "run_env_inherit": attr.string_list(),
        "srcs": attr.label_list(allow_files = True),
        "_executable": attr.bool(default = executable),
    }
    if executable:
        attrs["_program"] = attr.label(
            default = Label("//core/tests:wrapper_forward_exit_zero"),
            executable = True,
            cfg = "target",
        )
    return attrs

_fake_library = rule(
    implementation = _fake_upstream_impl,
    attrs = _fake_attrs(False),
)

_fake_binary = rule(
    implementation = _fake_upstream_impl,
    executable = True,
    attrs = _fake_attrs(True),
)

_fake_test = rule(
    implementation = _fake_upstream_impl,
    test = True,
    attrs = _fake_attrs(True),
)

_FIXTURE = dx_language_spec(what = "wrapper_forward", quality_specs = [("text", ["txt"])], allow_files = [".txt"])

_forward_library = dx_library_forward_rule(
    _FIXTURE,
    dx_forward_spec(
        provides = [DefaultInfo, QualitySourcesInfo],
        required_providers = [],
        upstream_providers = None,
    ),
)

_forward_binary = dx_executable_forward_rule(
    _FIXTURE,
    "executable",
    dx_forward_spec(
        provides = [DefaultInfo, QualitySourcesInfo],
        runtime = "mandatory",
    ),
)

_forward_test = dx_executable_forward_rule(
    _FIXTURE,
    "test",
    dx_forward_spec(
        provides = [DefaultInfo, QualitySourcesInfo],
        runtime = "mandatory",
    ),
)

def _lossy_binary_impl(ctx):
    """Forwards the executable and quality sources but drops InstrumentedFilesInfo."""
    upstream = dx_upstream(ctx)
    return [
        dx_symlink_default_info(ctx, "lossy"),
        upstream[RunEnvironmentInfo],
        QualitySourcesInfo(direct_sources = {"text": depset(ctx.files.srcs)}),
    ]

_lossy_binary = rule(
    implementation = _lossy_binary_impl,
    executable = True,
    attrs = {
        "srcs": attr.label_list(allow_files = [".txt"]),
        "upstream": attr.label(mandatory = True),
    },
)

def wrapper_forward_fixtures(name, hint):
    """Instantiates library, binary and test wrappers that forward testonly, args, env and aspect_hints."""
    dx_wrap(
        name = name + "_lib",
        upstream_rule = _fake_library,
        forward_rule = _forward_library,
        srcs = ["wrapper_forward_src.txt"],
        testonly = True,
        aspect_hints = [hint],
    )
    dx_wrap_binary(
        name = name + "_bin",
        upstream_rule = _fake_binary,
        forward_rule = _forward_binary,
        srcs = ["wrapper_forward_src.txt"],
        testonly = True,
        args = ["--forwarded"],
        aspect_hints = [hint],
        run_env = {"DX_FORWARD": "1"},
        run_env_inherit = ["HOME"],
    )
    dx_wrap_test(
        name = name + "_test",
        upstream_rule = _fake_test,
        forward_rule = _forward_test,
        srcs = ["wrapper_forward_src.txt"],
        testonly = True,
        args = ["--forwarded"],
        aspect_hints = [hint],
        run_env = {"DX_FORWARD": "1"},
        run_env_inherit = ["HOME"],
        env = {"DX_WRAP_ENV": "1"},
        env_inherit = ["USER"],
    )

    _fake_binary(
        name = name + "_lossy_upstream",
        testonly = True,
        srcs = ["wrapper_forward_src.txt"],
        args = ["--forwarded"],
        run_env = {"DX_FORWARD": "1"},
    )
    _lossy_binary(
        name = name + "_lossy",
        testonly = True,
        srcs = ["wrapper_forward_src.txt"],
        upstream = name + "_lossy_upstream",
        tags = ["manual"],
    )

_FORWARDED_KWARGS_CHECKS = [
    expect_equal("test kwargs keep manual", dx_forwarded_test_kwargs({"tags": [DX_UPSTREAM_TAG, "cpu:4"]}), {"tags": [DX_UPSTREAM_TAG, "cpu:4"]}),
    expect_equal("test kwargs forward timeout and flaky", dx_forwarded_test_kwargs({"timeout": "short", "flaky": True}), {"timeout": "short", "flaky": True}),
    expect_equal("test kwargs forward args", dx_forwarded_test_kwargs({"args": ["--x"]}), {"args": ["--x"]}),
    expect_equal("test kwargs forward data with args", dx_forwarded_test_kwargs({"args": ["--x"], "data": [":d"]}), {"args": ["--x"], "data": [":d"]}),
    expect_equal("test kwargs keep data upstream without args", dx_forwarded_test_kwargs({"data": [":d"]}), {}),
    expect_equal("test kwargs forward env", dx_forwarded_test_kwargs({"env": {"K": "1"}}), {"env": {"K": "1"}}),
    expect_equal("test kwargs forward env_inherit", dx_forwarded_test_kwargs({"env_inherit": ["HOME"]}), {"env_inherit": ["HOME"]}),
    expect_equal("test kwargs forward data with env", dx_forwarded_test_kwargs({"env": {"K": "1"}, "data": [":d"]}), {"env": {"K": "1"}, "data": [":d"]}),
    expect_equal("test kwargs forward toolchains with args", dx_forwarded_test_kwargs({"args": ["$(JAVA)"], "toolchains": [":t"]}), {"args": ["$(JAVA)"], "toolchains": [":t"]}),
    expect_equal("test kwargs keep toolchains upstream without args or env", dx_forwarded_test_kwargs({"toolchains": [":t"]}), {}),
    expect_equal(
        "run environment: wrapper env wins, inherited names union in order",
        dx_merge_run_environment({"A": "1", "B": "1"}, ["X", "Y"], {"B": "2"}, ["Y", "Z"]),
        struct(environment = {"A": "1", "B": "2"}, inherited_environment = ["X", "Y", "Z"]),
    ),
    expect_equal("test kwargs forward exec_properties", dx_forwarded_test_kwargs({"exec_properties": {"Pool": "gpu"}}), {"exec_properties": {"Pool": "gpu"}}),
    expect_equal("test kwargs drop other exec group properties", dx_forwarded_test_kwargs({"exec_properties": {"cpp_link.Pool": "c"}}), {}),
    expect_equal("test kwargs keep test and unprefixed properties", dx_forwarded_test_kwargs({"exec_properties": {"Pool": "a", "test.Pool": "b", "cpp_link.Pool": "c"}}), {"exec_properties": {"Pool": "a", "test.Pool": "b"}}),
    expect_equal("test kwargs forward exec_compatible_with", dx_forwarded_test_kwargs({"exec_compatible_with": ["@platforms//os:linux"]}), {"exec_compatible_with": ["@platforms//os:linux"]}),
    expect_equal("test kwargs forward test exec group", dx_forwarded_test_kwargs({"exec_group_compatible_with": {"test": ["@platforms//os:linux"]}}), {"exec_group_compatible_with": {"test": ["@platforms//os:linux"]}}),
    expect_equal("test kwargs keep other exec groups upstream", dx_forwarded_test_kwargs({"exec_group_compatible_with": {"cpp_link": ["@platforms//os:linux"]}}), {}),
    expect_equal("test kwargs forward only test exec group", dx_forwarded_test_kwargs({"exec_group_compatible_with": {"test": ["@platforms//os:linux"], "cpp_link": ["@platforms//cpu:x86_64"]}}), {"exec_group_compatible_with": {"test": ["@platforms//os:linux"]}}),
    expect_equal("test kwargs forward local", dx_forwarded_test_kwargs({"local": True}), {"local": True}),
    expect_equal("test kwargs keep local False", dx_forwarded_test_kwargs({"local": False}), {"local": False}),
    expect_equal("binary kwargs forward testonly", dx_binary_forward_kwargs({"testonly": True}), {"testonly": True}),
    expect_equal("binary kwargs forward args with data", dx_binary_forward_kwargs({"args": ["--x"], "data": [":d"]}), {"args": ["--x"], "data": [":d"]}),
    expect_equal("binary kwargs forward toolchains with args", dx_binary_forward_kwargs({"args": ["$(JAVA)"], "toolchains": [":t"]}), {"args": ["$(JAVA)"], "toolchains": [":t"]}),
    expect_equal("binary kwargs keep data upstream without args", dx_binary_forward_kwargs({"data": [":d"]}), {}),
    expect_equal("binary kwargs drop none args", dx_binary_forward_kwargs({"args": None}), {}),
    expect_equal("test kwargs empty stays empty", dx_forwarded_test_kwargs({}), {}),
]

def wrapper_forward_tests(name, fixture):
    """Instantiates the shared forward check over the fixtures, the lossy negative and the golden pin."""
    dx_wrapper_contract_tests(
        name = name,
        extra_checks = _FORWARDED_KWARGS_CHECKS,
        wrappers = {
            "binary": ":" + fixture + "_bin",
            "library": ":" + fixture + "_lib",
            "test": ":" + fixture + "_test",
        },
    )
    dx_wrapper_forward_subject(
        name = name + "_lossy_subject",
        testonly = True,
        kind = "binary",
        wrapper = ":" + fixture + "_lossy",
    )
    starlark_test(
        name = name + "_lossy",
        mode = "analysis",
        testonly = True,
        subjects = [":" + name + "_lossy_subject"],
        expected_observations = LOSSY_OBSERVATIONS.format(package = native.package_name(), name = name),
    )
    starlark_test(
        name = name + "_golden_pin",
        mode = "unit",
        checks = [
            expect_equal(
                "generator matches the observe format",
                dx_wrapper_forward_observations("pkg", "t", ["test", "library"]),
                PINNED_OBSERVATIONS,
            ),
            expect_equal(
                "overrides replace one field",
                dx_wrapper_forward_observations("pkg", "t", ["library"], {"library": {"args_match": "False"}}).count("field args_match=False"),
                1,
            ),
        ],
    )

LOSSY_OBSERVATIONS = """subject //{package}:{name}_lossy_subject
file {name}_lossy_subject.txt
field args_match=False
field aspect_hints_match=True
field env_match=True
field executable_forwarded=True
field kind=binary
field quality_only_on_wrapper=True
field runfiles_forwarded=True
field testonly_match=True
field upstream_instrumented=True
field wrapper_instrumented=False
field wrapper_quality_sources=True
aspect_field aspect_seen=True
aspect_field field_count=11
aspect_field has_subject=True
aspect_field subject_label=//{package}:{name}_lossy_subject
aspect_field transitive_count=0"""

PINNED_OBSERVATIONS = """subject //pkg:t_library
file t_library.txt
field args_match=True
field aspect_hints_match=True
field env_match=True
field kind=library
field quality_only_on_wrapper=True
field testonly_match=True
field upstream_instrumented=True
field wrapper_instrumented=True
field wrapper_quality_sources=True
aspect_field aspect_seen=True
aspect_field field_count=9
aspect_field has_subject=True
aspect_field subject_label=//pkg:t_library
aspect_field transitive_count=0
subject //pkg:t_test
file t_test.txt
field args_match=True
field aspect_hints_match=True
field env_match=True
field executable_forwarded=True
field kind=test
field quality_only_on_wrapper=True
field runfiles_forwarded=True
field testonly_match=True
field upstream_instrumented=True
field wrapper_instrumented=True
field wrapper_quality_sources=True
aspect_field aspect_seen=True
aspect_field field_count=11
aspect_field has_subject=True
aspect_field subject_label=//pkg:t_test
aspect_field transitive_count=0"""
