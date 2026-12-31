"""Rust browser binaries and tests bundled with wasm-bindgen."""

load("@dx_pins_data//:dx_rust.bzl", PINS = "DATA")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_rust//extensions/wasm_bindgen/private:wasm_bindgen_test.bzl", "rust_wasm_bindgen_test_binary")
load("@rules_rust//rust:defs.bzl", _rust_common = "rust_common")
load("@rules_rust_wasm_bindgen//:defs.bzl", "RustWasmBindgenInfo", _rust_wasm_bindgen = "rust_wasm_bindgen")
load("//core:cells.bzl", "compat_cases")
load("//core:entry.bzl", "dx_rejection", "dx_require_srcs", "dx_srcs_rejection")
load("//core:no_coverage.bzl", "COVERAGE_SETTINGS", "coverage_settings", "no_coverage_transition")
load("//core:platform.bzl", "platforms_transition")
load("//core:resources.bzl", "dx_test_resources", "dx_without_resource_tags")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wasm_bindgen_info.bzl", "DxWasmBindgenInfo")
load("//core:wrapper.bzl", "dx_declare_checked", "dx_forwarded_test_kwargs", "dx_platform_kwargs", "dx_quality_sources", "dx_run_env_attrs", "dx_run_environment", "dx_symlink_default_info", "dx_test_resources_attr", "dx_test_resources_execution_info", "dx_upstream_tags", "dx_without_platform_kwargs", "dx_without_warnings_attr", "dx_wrap_forward_kwargs", "dx_wrap_upstream_kwargs")
load("//core/modules:versions.bzl", "RUST_EDITION")
load("//rust/private/quality:checks.bzl", "RUST_CHECKS", "RUST_SOURCE_SPECS")
load("//rust/private/quality:target_lint.bzl", "cross_lint_compile_only", "rust_target_lint")
load("//rust/private/toolchain:browser_pins.bzl", "browser_platforms")
load(":defs.bzl", "RUST_SOURCE_EXTS", "rust_allow_unsafe_code", "rust_crate_name", "rust_libstdcxx_upstream", "rust_package_name_env")
load(":upstream.bzl", "rust_upstream", _rust_binary_rule = "rust_binary")

visibility(["//rust", "//rust/tests", "//rust/tests/fixtures/wasm_bindgen"])

_rust_binary = rust_upstream(_rust_binary_rule)

_WASM32_PLATFORM = Label("@rules_rust//rust/platform:wasm32")

_WASM_BINDGEN_CRATE = Label("//rust:wasm_bindgen")

def _brings_crate(target, name):
    """Whether a rust_binary dep is, or depends on, a crate called name."""
    if _rust_common.crate_group_info in target:
        variants = [(v.crate_info, v.dep_info) for v in target[_rust_common.crate_group_info].dep_variant_infos.to_list()]
    elif _rust_common.crate_info in target:
        variants = [(target[_rust_common.crate_info], target[_rust_common.dep_info])]
    else:
        return False
    for crate_info, dep_info in variants:
        if crate_info and crate_info.name == name:
            return True
        if dep_info and [crate for crate in dep_info.transitive_crates.to_list() if crate.name == name]:
            return True
    return False

def _rust_wasm_bindgen_dep_impl(ctx):
    """The wasm_bindgen crate as a crate group, empty when another dep already brings it."""
    crate = ctx.attr.deps[0]
    name = crate[_rust_common.crate_info].name
    if [dep for dep in ctx.attr.reached_by if _brings_crate(dep, name)]:
        return [_rust_common.crate_group_info(dep_variant_infos = depset()), DefaultInfo()]
    variant = _rust_common.dep_variant_info(
        crate_info = crate[_rust_common.crate_info],
        dep_info = crate[_rust_common.dep_info],
        build_info = None,
        cc_info = crate[CcInfo] if CcInfo in crate else None,
        crate_group_info = None,
    )
    return [
        _rust_common.crate_group_info(dep_variant_infos = depset([variant])),
        DefaultInfo(runfiles = crate[DefaultInfo].default_runfiles),
    ]

_rust_wasm_bindgen_dep = rule(
    implementation = _rust_wasm_bindgen_dep_impl,
    doc = "Adds the wasm_bindgen crate to a browser binary unless another dep already brings a crate of that name.",
    attrs = {
        "deps": attr.label_list(
            doc = "The wasm_bindgen crate; named deps so rust-analyzer sees it through the group.",
            mandatory = True,
            providers = [_rust_common.crate_info],
        ),
        "reached_by": attr.label_list(doc = "The binary's other deps."),
    },
    provides = [_rust_common.crate_group_info],
)

def _with_wasm_bindgen(name, deps, private):
    """deps plus the wasm_bindgen crate when no dep brings one, so an unused direct dep never reaches clippy."""
    if deps == None:
        deps = []
    if type(deps) == "list" and _WASM_BINDGEN_CRATE in [native.package_relative_label(dep) for dep in deps]:
        return deps
    _rust_wasm_bindgen_dep(name = name, deps = [_WASM_BINDGEN_CRATE], reached_by = deps, **private)
    return deps + [":" + name]

def _rust_wasm_input_impl(ctx):
    """Forwards one Wasm module built without coverage instrumentation."""
    target = ctx.attr.wasm_file[0]
    return [
        DefaultInfo(
            files = target[DefaultInfo].files,
            runfiles = target[DefaultInfo].default_runfiles,
        ),
        target[_rust_common.crate_info],
        target[_rust_common.dep_info],
    ]

_rust_wasm_input = rule(
    implementation = _rust_wasm_input_impl,
    doc = "Builds one Wasm module without coverage instrumentation.",
    attrs = {
        "wasm_file": attr.label(
            doc = "The Rust binary to forward.",
            mandatory = True,
            cfg = no_coverage_transition,
            providers = [_rust_common.crate_info, _rust_common.dep_info],
        ),
    },
    provides = [_rust_common.crate_info, _rust_common.dep_info],
)

def _no_coverage_settings(settings, _attr, _platforms):
    return coverage_settings(settings)

_wasm32_transition = platforms_transition(
    _no_coverage_settings,
    inputs = COVERAGE_SETTINGS,
    outputs = COVERAGE_SETTINGS,
    platforms = lambda _attr, _current: [str(_WASM32_PLATFORM)],
)

def _rust_browser_forward_impl(ctx):
    """Forwards the bindgen bundle with the crate the browser test reads."""
    upstream = ctx.attr.upstream
    crate = ctx.attr.wasm_file[0]
    bundle = upstream[RustWasmBindgenInfo]
    default, js = upstream[DefaultInfo], bundle.js
    if ctx.attr.bindgen_target == "nodejs":
        scope = ctx.actions.declare_file(ctx.label.name + "_bindgen/package.json")
        ctx.actions.write(scope, json.encode({}))
        default = DefaultInfo(
            files = depset([scope], transitive = [default.files]),
            runfiles = ctx.runfiles([scope]).merge(default.default_runfiles),
        )
        js = depset([scope], transitive = [js])
    providers = [
        default,
        bundle,
        DxWasmBindgenInfo(js = js, snippets = bundle.snippets, ts = bundle.ts, wasm = bundle.wasm),
        crate[_rust_common.crate_info],
        crate[_rust_common.dep_info],
        dx_quality_sources(ctx.files.srcs, RUST_SOURCE_SPECS, str(ctx.label)),
    ]
    if OutputGroupInfo in upstream:
        providers.append(upstream[OutputGroupInfo])
    return providers

_rust_browser_forward = rule(
    implementation = _rust_browser_forward_impl,
    doc = "Forwards one wasm-bindgen bundle of a rust_wasm_bindgen_binary.",
    attrs = {
        "bindgen_target": attr.string(doc = "The wasm-bindgen target.", mandatory = True),
        "srcs": attr.label_list(doc = "The binary sources.", allow_files = RUST_SOURCE_EXTS),
        "upstream": attr.label(doc = "The wasm-bindgen bundle.", mandatory = True, providers = [RustWasmBindgenInfo]),
        "wasm_file": attr.label(doc = "The Wasm binary.", mandatory = True, cfg = _wasm32_transition),
    },
    provides = [_rust_common.crate_info, _rust_common.dep_info],
)

def _rust_browser_test_crate_impl(ctx):
    """Forwards the crate of a browser test as its test run compiles it."""
    crate = ctx.attr.wasm_file[0]
    return [
        crate[_rust_common.crate_info],
        crate[_rust_common.dep_info],
        dx_quality_sources(ctx.files.srcs, RUST_SOURCE_SPECS, str(ctx.label)),
    ]

_rust_browser_test_crate = rule(
    implementation = _rust_browser_test_crate_impl,
    doc = "The crate of a rust_wasm_bindgen_test compiled with cfg(test), for its check targets and lint tests.",
    attrs = {
        "srcs": attr.label_list(doc = "The test sources.", allow_files = RUST_SOURCE_EXTS),
        "wasm_file": attr.label(doc = "The rust_wasm_bindgen_test_binary.", mandatory = True, cfg = _wasm32_transition),
    },
    provides = [_rust_common.crate_info, _rust_common.dep_info],
)

def _browser_bundle(name, srcs, crate_name, edition, visibility, checks, kwargs, test_crate = None, target = "web", bindgen_flags = []):
    """Declares a wasm-bindgen bundle and, when checks is set, the check targets of its sources. test_crate names the target that holds the sources of a browser test for its checks, because the bundle leaves out the code under cfg(test)."""
    kwargs = cross_lint_compile_only(kwargs)
    kwargs = rust_target_lint(name, kwargs, test_crate)
    upstream = name + "_upstream"
    wasm_input = name + "_wasm_input"
    bindgen = name + "_bindgen"
    private = {
        "tags": dx_upstream_tags(None),
        "testonly": kwargs.get("testonly"),
        "target_compatible_with": kwargs.get("target_compatible_with"),
        "visibility": ["//visibility:private"],
    }
    kwargs["deps"] = _with_wasm_bindgen(name + "_wasm_bindgen", kwargs.get("deps"), private)
    _rust_binary(
        name = upstream,
        **dx_wrap_upstream_kwargs(rust_libstdcxx_upstream(dict(kwargs, crate_name = rust_crate_name(name, crate_name), edition = edition, rustc_env = rust_package_name_env(name, kwargs.get("rustc_env"))), link = True), srcs),
    )
    _rust_wasm_input(name = wasm_input, wasm_file = upstream, **private)
    _rust_wasm_bindgen(name = bindgen, wasm_file = wasm_input, target = target, bindgen_flags = bindgen_flags, out_name = name, **private)
    dx_declare_checked(
        _rust_browser_forward,
        name = name,
        checks = checks,
        srcs = srcs if test_crate == None else None,
        upstream = bindgen,
        bindgen_target = target,
        wasm_file = wasm_input,
        visibility = visibility,
        **dx_wrap_forward_kwargs(kwargs),
    )
    if test_crate != None:
        rust_wasm_bindgen_test_binary(
            name = test_crate + "_upstream",
            wasm = ":" + name,
            **(private | {key: kwargs[key] for key in ("crate_features", "lint_config", "rustc_flags") if key in kwargs}),
        )
        _rust_browser_test_crate(name = test_crate, srcs = srcs, wasm_file = test_crate + "_upstream", **(private | {"tags": kwargs["tags"]}))

def rust_wasm_bindgen_binary(
        name,
        *,
        srcs = None,
        crate_name = None,
        edition = RUST_EDITION,
        visibility = None,
        allow_unsafe_code = False,
        target = "web",
        bindgen_flags = [],
        **kwargs):
    """A Rust binary built to WebAssembly and bundled with wasm-bindgen for target: web, bundler, nodejs, no-modules or deno. deps gets the wasm_bindgen crate unless a dep already brings one. allow_unsafe_code = True lets the crate use unsafe code."""
    dx_require_srcs("rust_wasm_bindgen_binary", name, srcs)
    _browser_bundle(name, srcs, crate_name, edition, visibility, RUST_CHECKS, rust_allow_unsafe_code("rust_wasm_bindgen_binary", name, kwargs, allow_unsafe_code), target = target, bindgen_flags = bindgen_flags)

_TEST_BROWSER = str(Label("//rust/private/toolchain:test_browser"))

# Why: only the platforms with a pinned test browser can run browser tests.
_BROWSER_COMPATIBLE_WITH = select(compat_cases([Label("//core/env:" + platform) for platform in browser_platforms(PINS)], "rust"))

def _browser_compatible_with(kwargs):
    """Returns the caller's constraints limited to the platforms with a pinned browser."""
    return (kwargs.get("target_compatible_with") or []) + _BROWSER_COMPATIBLE_WITH

_RustBrowserCrateInfo = provider(doc = "Marks a crate accepted for a browser test.", fields = [])

def _rust_browser_crate_impl(ctx):
    """Rejects a crate that is not a wasm-bindgen bundle."""
    if RustWasmBindgenInfo not in ctx.attr.crate:
        fail("rust_wasm_bindgen_test needs crate '{}' to be a rust_wasm_bindgen_binary".format(ctx.attr.crate.label))
    return [_RustBrowserCrateInfo()]

rust_browser_crate = rule(
    implementation = _rust_browser_crate_impl,
    doc = "Accepts the crate of one rust_wasm_bindgen_test.",
    attrs = {
        "crate": attr.label(doc = "The crate under test.", mandatory = True),
    },
)

def _browser_transition_impl(settings, _attr):
    """Pins the managed test browser."""
    return coverage_settings(settings) | {_TEST_BROWSER: "firefox"}

_browser_transition = transition(
    implementation = _browser_transition_impl,
    inputs = COVERAGE_SETTINGS,
    outputs = [_TEST_BROWSER] + COVERAGE_SETTINGS,
)

def _runner_transition_impl(settings, _attr):
    return coverage_settings(settings) | {"//command_line_option:compilation_mode": "opt"}

_runner_transition = transition(
    implementation = _runner_transition_impl,
    inputs = COVERAGE_SETTINGS,
    outputs = ["//command_line_option:compilation_mode"] + COVERAGE_SETTINGS,
)

def _rust_wasm_bindgen_browser_test_impl(ctx):
    """Runs the test binary under the managed browser."""
    wasm = ctx.attr.wasm_file[0]
    browser = ctx.attr._browser[0][platform_common.ToolchainInfo]
    crate = ctx.attr.crate
    providers = [
        dx_symlink_default_info(
            ctx,
            "rust_wasm_bindgen_test",
            extra_runfiles = ctx.runfiles(files = [ctx.executable.wasm_file], transitive_files = browser.all_test_files).merge(wasm[DefaultInfo].default_runfiles),
        ),
        dx_run_environment(ctx, RunEnvironmentInfo(environment = {
            "BROWSER": rlocation_path(ctx, browser.browser),
            "BROWSER_TYPE": browser.browser_type,
            "CARGO_MANIFEST_DIR": "/".join([part for part in [ctx.label.workspace_root, ctx.label.package] if part]),
            "TEST_WASM_BINARY": rlocation_path(ctx, ctx.executable.wasm_file),
            "WASM_BINDGEN_TEST_RUNNER": rlocation_path(ctx, browser.wasm_bindgen_test_runner),
            "WASM_BINDGEN_USE_BROWSER": "1",
            "WEBDRIVER": rlocation_path(ctx, browser.webdriver),
            "WEBDRIVER_ARGS": " ".join(browser.webdriver_args),
            "WEBDRIVER_JSON": rlocation_path(ctx, browser.webdriver_json),
        })),
        crate[_rust_common.crate_info],
    ]
    if _rust_common.dep_info in crate:
        providers.append(crate[_rust_common.dep_info])
    return providers + dx_test_resources_execution_info(ctx)

_rust_wasm_bindgen_browser_test = rule(
    implementation = _rust_wasm_bindgen_browser_test_impl,
    doc = "Runs one rust_wasm_bindgen_test_binary in the managed browser.",
    test = True,
    attrs = {
        "browser_crate": attr.label(doc = "The rust_browser_crate of this test.", mandatory = True, providers = [_RustBrowserCrateInfo]),
        "crate": attr.label(
            doc = "The Rust crate whose providers format and lint checks read.",
            mandatory = True,
            providers = [[_rust_common.crate_info]],
        ),
        "data": attr.label_list(doc = "Runtime files for forwarded args.", allow_files = True),
        "upstream": attr.label(
            doc = "The program that starts the browser and the test binary.",
            default = "@rules_rs//rs/private/wasm_bindgen:wasm_bindgen_test_runner_wrapper",
            executable = True,
            cfg = _runner_transition,
        ),
        "wasm_file": attr.label(
            doc = "The rust_wasm_bindgen_test_binary.",
            mandatory = True,
            executable = True,
            cfg = _wasm32_transition,
        ),
        "_browser": attr.label(
            default = "//rust/private/toolchain/wasm_bindgen:browser",
            providers = [platform_common.ToolchainInfo],
            cfg = _browser_transition,
        ),
    } | dx_run_env_attrs() | dx_test_resources_attr(),
)

_FORWARDER_ONLY_KWARGS = ("tags", "timeout", "shard_count", "size", "local", "flaky", "args", "env", "env_inherit", "target_compatible_with")

def _rust_browser_test(name, wasm, checked, **kwargs):
    """Runs the bundle under the managed browser. checked names the target that holds the sources the check targets read."""
    forward = dx_forwarded_test_kwargs(kwargs)
    forward.setdefault("size", "medium")
    upstream = {k: v for k, v in dx_without_platform_kwargs(kwargs).items() if k not in _FORWARDER_ONLY_KWARGS}
    user_tags = forward.pop("tags", [])
    rust_wasm_bindgen_test_binary(
        name = name + "_upstream",
        wasm = wasm,
        tags = dx_upstream_tags(dx_without_resource_tags(user_tags)),
        testonly = True,
        visibility = ["//visibility:private"],
        **{k: v for k, v in upstream.items() if k not in ("testonly", "visibility")},
    )
    compatible_with = _browser_compatible_with(kwargs)
    rust_browser_crate(
        name = name + "_browser_crate",
        crate = wasm,
        target_compatible_with = compatible_with,
        testonly = True,
        visibility = ["//visibility:private"],
    )
    dx_declare_checked(
        _rust_wasm_bindgen_browser_test,
        name = name,
        checks = RUST_CHECKS,
        checked_target = checked,
        crate = wasm,
        browser_crate = name + "_browser_crate",
        wasm_file = name + "_upstream",
        tags = dx_without_resource_tags(user_tags),
        test_resources = dx_test_resources(forward["size"], user_tags),
        visibility = kwargs.get("visibility"),
        **(forward | dx_platform_kwargs(dict(kwargs, target_compatible_with = compatible_with))),
    )

def rust_wasm_bindgen_test_rejection(name, srcs, crate, kwargs):
    """Returns the rejection for a rust_wasm_bindgen_test without exactly one of srcs or crate, or with lint settings beside crate, or None."""
    if (crate == None) == (srcs == None):
        return dx_rejection("rust_wasm_bindgen_test", name, "needs exactly one of srcs or crate.")
    if crate != None and "lint_config" in kwargs:
        return dx_rejection("rust_wasm_bindgen_test", name, "has a crate; set allow_unsafe_code or lint_config on the crate.")
    return dx_srcs_rejection("rust_wasm_bindgen_test", name, srcs) if crate == None else None

def rust_wasm_bindgen_test(
        name,
        *,
        srcs = None,
        crate = None,
        edition = RUST_EDITION,
        visibility = None,
        allow_unsafe_code = False,
        **kwargs):
    """Runs #[wasm_bindgen_test] cases in a managed browser; set srcs for a new test crate or crate for a rust_wasm_bindgen_binary. allow_unsafe_code = True lets the crate use unsafe code."""
    kwargs = rust_allow_unsafe_code("rust_wasm_bindgen_test", name, kwargs, allow_unsafe_code)
    rejection = rust_wasm_bindgen_test_rejection(name, srcs, crate, kwargs)
    if rejection != None:
        fail(rejection)
    checked = name
    if srcs != None:
        checked = name + "_test_crate"
        wasm = name + "_crate"
        crate_root = kwargs.pop("crate_root", None)
        if crate_root == None and type(srcs) == "list" and len(srcs) == 1:
            crate_root = srcs[0]
        binary = {key: kwargs.pop(key) for key in ("deps", "proc_macro_deps", "crate_name", "compile_data", "rustc_env", "rustc_env_files", "aliases", "warnings_as_errors", "lint_config") if key in kwargs}
        binary |= {key: kwargs[key] for key in ("crate_features", "rustc_flags") if key in kwargs}
        if crate_root != None:
            binary["crate_root"] = crate_root
        _browser_bundle(
            wasm,
            srcs,
            binary.pop("crate_name", None),
            edition,
            ["//visibility:private"],
            None,
            binary | {"tags": dx_upstream_tags(dx_without_resource_tags(kwargs.get("tags"))), "target_compatible_with": kwargs.get("target_compatible_with"), "testonly": True},
            test_crate = checked,
        )
        crate = ":" + wasm
    _rust_browser_test(name, crate, checked, visibility = visibility, **dx_without_warnings_attr(kwargs))
