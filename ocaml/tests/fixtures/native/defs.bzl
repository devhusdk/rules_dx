"""Test-only rules that build a target under the native OCaml emitter, and where C libraries link."""

load("//cli/launcher:defs.bzl", "DxLaunchInfo", "native_launch_descriptor_path")
load("//core:wrapper.bzl", "dx_lcov_merger_attr")

visibility([
    "//ocaml/tests/fixtures/dune_cc_libs",
    "//ocaml/tests/fixtures/dune_lib",
    "//ocaml/tests/fixtures/dune_site",
    "//ocaml/tests/fixtures/dune_stubs",
    "//ocaml/tests/fixtures/negative",
    "//ocaml/tests/fixtures/stubs",
    "//ocaml/tests/fixtures/stubs/doubled",
])

# Why: Windows bytecode cannot load the C stubs of cc_deps.
CC_DEPS_COMPATIBLE_WITH = select({
    "//ocaml/private/toolchain:windows_sys": [],
    "@platforms//os:windows": ["@platforms//:incompatible"],
    "//conditions:default": [],
})

_EMITTER = str(Label("//ocaml/private/toolchain:emitter"))

def _sys_impl(_settings, _attr):
    return {_EMITTER: "sys"}

_sys = transition(
    implementation = _sys_impl,
    inputs = [],
    outputs = [_EMITTER],
)

def _sys_cell_test_impl(ctx):
    target = ctx.attr.target[0]
    info = target[DefaultInfo]
    executable = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.symlink(output = executable, target_file = info.files_to_run.executable, is_executable = True)
    files = [executable, info.files_to_run.executable]
    if DxLaunchInfo in target:
        descriptor = ctx.actions.declare_file(native_launch_descriptor_path(ctx.label.name))
        ctx.actions.symlink(output = descriptor, target_file = target[DxLaunchInfo].descriptor)
        files.append(descriptor)
    return [
        DefaultInfo(
            executable = executable,
            runfiles = ctx.runfiles(files).merge(info.default_runfiles),
        ),
        coverage_common.instrumented_files_info(ctx, dependency_attributes = ["target"]),
        target[RunEnvironmentInfo] if RunEnvironmentInfo in target else RunEnvironmentInfo(),
    ]

sys_cell_test = rule(
    implementation = _sys_cell_test_impl,
    doc = "Runs one ocaml_test built with the native (sys) emitter.",
    test = True,
    attrs = dx_lcov_merger_attr() | {
        "target": attr.label(mandatory = True, cfg = _sys, executable = True, doc = "The ocaml_test to build natively."),
    },
)
