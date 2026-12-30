"""Minimal Python wrappers."""

load("@bazel_skylib//rules:native_binary.bzl", "native_binary")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_py//py:defs.bzl", _PyInfo = "PyInfo", _PyWheelsInfo = "PyWheelsInfo", _py_binary = "py_binary", _py_library = "py_library", _py_pytest_test = "py_pytest_test", _py_test = "py_test")
load("@rules_py//py/private:import_dirs_info.bzl", "ImportDirsInfo")
load("@rules_py//py/private:pyc.bzl", "PycInfo")
load("//core:cells.bzl", "compat_cases")
load("//core:entry.bzl", "dx_entry_quality_srcs", "dx_infer_main", "dx_main_candidates", "dx_require_srcs", "dx_srcs_with")
load("//core:fuzz.bzl", "dx_fuzz_test")
load("//core:fuzz_bench.bzl", "dx_lib_bench_test")
load("//core:platform.bzl", "moved_platform_transition", "platform_transition")
load("//core:wrapper.bzl", "dx_append_flags", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_private_dep_rule", "dx_upstream_tags", "dx_warnings_flags", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/platforms:limits.bzl", "LIMITS")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//python/private/quality:checks.bzl", "PYTHON_CHECKS", "PYTHON_SOURCE_SPECS", "python_library_checks")
load("//tools/docs/python:aspect.bzl", "PYTHON_DOCS_ATTRS", "python_library_docs")

visibility(["//python", "//python/tests"])

_DX_PY_LIBRARY_PROVIDES = [
    _PyInfo,
    _PyWheelsInfo,
    DefaultInfo,
    InstrumentedFilesInfo,
    QualitySourcesInfo,
]

_DX_PY_BINARY_PROVIDES = [
    _PyInfo,
    DefaultInfo,
    InstrumentedFilesInfo,
    QualitySourcesInfo,
]

_DX_PY_SOURCE_EXTS = [".py", ".pyi"]

_PYTHON = dx_language_spec(what = "python_*", quality_specs = PYTHON_SOURCE_SPECS, allow_files = _DX_PY_SOURCE_EXTS)

_EMULATION_ATTRS = {"platform": attr.label(
    doc = "Platform the target is built for, or the current one when unset.",
    providers = [platform_common.PlatformInfo],
)}

_STUB_ATTRS = {"pyi_srcs": attr.label_list(
    doc = "Type stubs of the modules of this target.",
    allow_files = True,
)}

_ASPECT_ATTRS = {"venv": attr.label(
    doc = "The upstream binary again, under the name that py_pex_binary and py_image_layer walk.",
    cfg = platform_transition,
)}

_WINDOWS_X86_64 = Label("//tools/platforms:windows_x86_64")

_DEP_GROUP = str(Label("@rules_py//uv/private/constraints/dep_group:dep_group"))
_DEP_GROUP_BASELINE = str(Label("@rules_py//uv/private/constraints/dep_group:baseline"))

def _in_any_dep_group(settings, _attr, _platforms):
    """Matches any_dep_group_transition of rules_py for a library, which keeps a selected dep_group."""
    selected = settings[_DEP_GROUP]
    group = selected or "*"
    baseline = settings[_DEP_GROUP_BASELINE]
    if baseline == "<unset>" and not selected:
        baseline = selected
    return {_DEP_GROUP: group, _DEP_GROUP_BASELINE: baseline}

_library_transition = moved_platform_transition(
    _in_any_dep_group,
    inputs = [_DEP_GROUP, _DEP_GROUP_BASELINE],
    outputs = [_DEP_GROUP, _DEP_GROUP_BASELINE],
    library = True,
)

_python_library_forward = dx_library_forward_rule(
    _PYTHON,
    dx_forward_spec(
        provides = _DX_PY_LIBRARY_PROVIDES,
        required_providers = [(_PyInfo, "PyInfo"), (_PyWheelsInfo, "PyWheelsInfo")],
        upstream_providers = [[_PyInfo]],
        quiet_providers = [ImportDirsInfo, PycInfo],
        extra_attrs = PYTHON_DOCS_ATTRS | _STUB_ATTRS,
        extra_quality_attrs = ["pyi_srcs"],
        cfg = _library_transition,
    ),
)

_python_forward_binary = dx_executable_forward_rule(
    _PYTHON,
    "executable",
    dx_forward_spec(
        provides = _DX_PY_BINARY_PROVIDES,
        required_providers = [(_PyInfo, "PyInfo")],
        upstream_providers = [[_PyInfo]],
        quiet_providers = [ImportDirsInfo, PycInfo],
        extra_attrs = _EMULATION_ATTRS | _STUB_ATTRS | _ASPECT_ATTRS,
        extra_quality_attrs = ["pyi_srcs"],
        upstream_cfg = platform_transition,
        runtime = "mandatory",
        keep_upstream_files = True,
    ),
)

_python_forward_test = dx_executable_forward_rule(
    _PYTHON,
    "test",
    dx_forward_spec(
        provides = _DX_PY_BINARY_PROVIDES,
        required_providers = [(_PyInfo, "PyInfo")],
        upstream_providers = [[_PyInfo]],
        quiet_providers = [ImportDirsInfo, PycInfo],
        extra_attrs = dx_lcov_merger_attr() | _EMULATION_ATTRS | _STUB_ATTRS,
        extra_quality_attrs = ["pyi_srcs"],
        upstream_cfg = platform_transition,
        runtime = "mandatory",
    ),
)

def python_main(kind, name, main, srcs):
    """Returns main, or the src named like the target in any directory, or the only src."""
    return dx_infer_main(kind, name, main, srcs, dx_main_candidates(name, ".py"), srcs_only = True)

def _stubs(kwargs):
    return {"pyi_srcs": kwargs.get("pyi_srcs")}

def python_library(name, srcs = None, visibility = None, dep_group = None, **kwargs):
    """Minimal wrapper over py_library. dep_group is the dependency group whose packages the checks of the library see; without it they take each package from the first group that has it."""
    dx_wrap(name, _py_library, _python_library_forward, srcs, checks = python_library_checks(dep_group), outputs = {"docs": python_library_docs}, visibility = visibility, extra_forward_kwargs = _stubs(kwargs), **kwargs)

def _x86_64_on_windows_arm64(kwargs):
    """Returns the forwarder kwargs that build the target for x86_64 Windows when the current platform is Windows arm64."""
    if not kwargs.pop("x86_64_on_windows_arm64", False):
        return {}
    return {"platform": select({
        Label("//python/private:windows_arm64"): _WINDOWS_X86_64,
        "//conditions:default": None,
    })}

def python_binary(name, *, srcs = None, main = None, main_module = None, entry_point = None, visibility = None, **kwargs):
    """Wrapper over py_binary. main is name.py, else the single src. main_module runs that module as python -m does, and main then only names the file it is in. entry_point is module:function, as in project.scripts, and takes neither. x86_64_on_windows_arm64 runs it as x86_64 under emulation there, for wheels that have no arm64 build."""
    emulation = _x86_64_on_windows_arm64(kwargs)
    srcs = srcs if srcs != None else []
    if entry_point != None and (main != None or main_module != None):
        fail("python_binary %s: entry_point takes neither main nor main_module" % name)
    if main_module == None and entry_point == None:
        main = python_main("python_binary", name, main, srcs)
    entry = main
    if main_module != None:
        entry = _write_entry(name + "_main_module", [
            "import runpy",
            "",
            "runpy.run_module({}, run_name=\"__main__\", alter_sys=True)".format(repr(main_module)),
        ], kwargs)
    if entry_point != None:
        module, separator, function = entry_point.partition(":")
        if not (module and separator and function):
            fail("python_binary %s: entry_point is module:function, not %r" % (name, entry_point))
        entry = _write_entry(name + "_entry_point", [
            "import sys",
            "",
            "from {} import {}".format(module, function.split(".")[0]),
            "",
            "sys.exit({}())".format(function),
        ], kwargs)
    _declare_binary(name, srcs, main, entry, visibility, emulation, kwargs)

def _declare_binary(name, srcs, main, entry, visibility, emulation, kwargs):
    upstream_srcs = srcs if entry == main else (srcs if main == None else dx_srcs_with(srcs, main)) + [entry]
    dx_wrap_binary(name, _py_binary, _python_forward_binary, upstream_srcs, checks = PYTHON_CHECKS, visibility = visibility, upstream_kwargs = dict(kwargs, main = entry), extra_forward_kwargs = emulation | _stubs(kwargs) | {"venv": name + "_upstream"}, quality_srcs = dx_entry_quality_srcs(main, srcs), **kwargs)

def _write_entry(name, lines, kwargs):
    entry = name + ".py"
    write_file(
        name = name,
        out = entry,
        content = lines + [""],
        tags = dx_upstream_tags(kwargs.get("tags")),
        testonly = kwargs.get("testonly", False),
        visibility = ["//visibility:private"],
    )
    return entry

def python_test_rejection(kind, name, runner, kwargs):
    """Returns the rejection for a bad pytest or plain runner or its kwargs, or None."""
    target = "{} //{}:{}".format(kind, native.package_name(), name)
    if runner not in ("pytest", "plain"):
        return target + " runner must be \"pytest\" or \"plain\", got %r." % (runner,)
    if runner == "pytest" and "main" in kwargs:
        return target + " with runner = \"pytest\" runs pytest; set runner = \"plain\" to use main."
    return None

_python_test_sitecustomize = dx_private_dep_rule(
    Label("//python/private/coverage:sitecustomize"),
    _DX_PY_LIBRARY_PROVIDES,
    "Provides the sitecustomize every python_test loads: temp files under TEST_TMPDIR with either runner, a check that the tests of the target run to their end, and coverage under bazel coverage.",
)

_python_runner_plugin = dx_private_dep_rule(
    Label("//python/private:bench_plugin"),
    _DX_PY_LIBRARY_PROVIDES,
    "Provides the pytest plugin python_bench loads.",
)

def _python_test(name, *, kind, srcs = None, main = None, runner = "pytest", visibility = None, **kwargs):
    """Declares a python_test whose errors name kind, the macro the user called."""
    emulation = _x86_64_on_windows_arm64(kwargs)
    if main != None:
        kwargs["main"] = main
    rejection = python_test_rejection(kind, name, runner, kwargs)
    if rejection != None:
        fail(rejection)
    _python_test_sitecustomize(
        name = name + "_sitecustomize",
        testonly = True,
        tags = dx_upstream_tags(kwargs.get("tags")),
        visibility = ["//visibility:private"],
    )
    kwargs["deps"] = kwargs.get("deps", []) + [":" + name + "_sitecustomize"]
    kwargs = dx_warnings_flags(kwargs, "interpreter_options", ["-Werror"])
    if runner == "plain":
        kwargs = dx_append_flags(kwargs, "interpreter_options", ["-Xdx_plain_runner"])
        main = python_main(kind, name, main, srcs)
        dx_wrap_test(name, _py_test, _python_forward_test, srcs, checks = PYTHON_CHECKS, visibility = visibility, upstream_kwargs = dict(kwargs, main = main), extra_forward_kwargs = emulation | _stubs(kwargs), quality_srcs = dx_entry_quality_srcs(main, srcs), upstream_env = True, **kwargs)
    else:
        dx_require_srcs(kind, name, srcs)
        kwargs = dx_append_flags(kwargs, "interpreter_options", ["-Xdx_pytest_runner"])
        dx_wrap_test(name, _py_pytest_test, _python_forward_test, srcs, checks = PYTHON_CHECKS, visibility = visibility, extra_forward_kwargs = emulation | _stubs(kwargs), upstream_env = True, **kwargs)

def python_test(name, *, srcs = None, main = None, runner = "pytest", visibility = None, **kwargs):
    """Wrapper over py_pytest_test, or py_test for the plain runner, which fails when main defines tests that it never runs. Either runner points tempfile at TEST_TMPDIR. The interpreter runs with -Werror unless warnings_as_errors is False. x86_64_on_windows_arm64 runs it as x86_64 under emulation there, for wheels that have no arm64 build."""
    _python_test(name, kind = "python_test", srcs = srcs, main = main, runner = runner, visibility = visibility, **kwargs)

# Why: the platforms of python_fuzz in python/lang.json, which holds the reason (Atheris).
FUZZ_COMPATIBLE_WITH = select(compat_cases([Label("//core/env:" + platform) for platform in LIMITS["python_fuzz"]["platforms"]], "python_fuzz"))

def _python_fuzz_binary(name, *, srcs, main, visibility = None, **kwargs):
    target = native.package_relative_label(main)
    if target.package != native.package_name() or target.repo_name != native.package_relative_label(":" + name).repo_name:
        fail("python_fuzz_test //{}:{} main must be a file of its own package, got {}".format(native.package_name(), name, main))
    entry = _write_entry(name + "_fuzz_main", [
        "import os",
        "import runpy",
        "import sys",
        "",
        "import atheris",
        "",
        "sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))",
        "with atheris.instrument_imports():",
        "    runpy.run_module({}, run_name=\"__main__\", alter_sys=True)".format(repr(target.name.removesuffix(".py").replace("/", "."))),
    ], kwargs)
    _declare_binary(name, srcs or [], main, entry, visibility, _x86_64_on_windows_arm64(kwargs), kwargs)

def python_fuzz_test(name, *, srcs = None, main = None, deps = None, visibility = None, tags = None, **kwargs):
    """An atheris fuzz binary plus a runner for dx fuzz. main is name.py, else the single src. It instruments the modules main imports, and main itself, for coverage. rules_dx builds atheris from source, so deps must not list it."""
    dx_fuzz_test(
        name,
        _python_fuzz_binary,
        {"srcs": srcs, "main": python_main("python_fuzz_test", name, main, srcs), "deps": (deps or []) + [Label("@dx_atheris//:atheris")], "target_compatible_with": FUZZ_COMPATIBLE_WITH},
        tags = tags,
        visibility = visibility,
        fuzz_rule = native_binary,
        fuzz_kwargs = {"src": ":" + name + "_bin", "out": name + "_fuzz"},
        compatible_with = FUZZ_COMPATIBLE_WITH,
        **kwargs,
    )

def python_bench(name, *, srcs = None, args = None, tags = None, deps = None, **kwargs):
    """python_test run by dx bench: pytest-benchmark numbers land in dx-bench.json."""
    dx_require_srcs("python_bench", name, srcs)
    dx_lib_bench_test(name, _python_runner_plugin, _python_test, dict(kwargs, kind = "python_bench", srcs = srcs, args = ["-p", "dx_bench_plugin", "--benchmark-only"] + (args or []), deps = deps), tags = tags)
