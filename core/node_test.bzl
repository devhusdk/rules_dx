"""Shared Jest, vitest and plain Node test core for the JavaScript and TypeScript wrappers."""

load("//core:platform.bzl", "PLATFORMS_ATTRS", "moved_platform_transition")
load("//core:wrapper.bzl", "dx_args_label_error", "dx_forward_attrs", "dx_forward_data_attr", "dx_forwarded_quiet", "dx_lcov_merger_attr", "dx_list", "dx_quality_sources", "dx_run_env_attrs", "dx_run_environment", "dx_symlink_default_info", "dx_test_resources_attr", "dx_test_resources_execution_info")
load("//core/quality:sources.bzl", "QualitySourcesInfo")

visibility(["//javascript/...", "//typescript/..."])

ROOT_NODE_MODULES = "//:node_modules"

_ROOT_PACKAGE_JSON = "//:package_json"

_RUNNERS = ["jest", "node", "vitest"]

_JEST_ONLY_KEYS = [
    "snapshots",
    "run_in_band",
    "colors",
    "auto_configure_reporters",
    "auto_configure_test_sequencer",
    "snapshots_ext",
    "quiet_snapshot_updates",
]

def _node_test_chdir(label, kwargs):
    """Returns the working directory of a jest or vitest test: the package of a main-repository package_json below the root, or None."""
    if label == None or "chdir" in kwargs:
        return None
    if label.repo_name != "" or label.package == "":
        return None
    return label.package

def node_jest_upstream_attrs(node_modules, kwargs, package_json_label = None):
    """Returns the jest_test attributes dx sets; pops fixed_args from kwargs."""
    attrs = {
        "node_modules": node_modules,
        "fixed_args": kwargs.pop("fixed_args", None) or [],
    }
    chdir = _node_test_chdir(package_json_label, kwargs)
    if chdir != None:
        attrs["chdir"] = chdir
    return attrs

def node_vitest_upstream_attrs(driver, srcs, node_modules, config, kwargs, package_json_label, present, browser = None):
    """Returns the js_test attributes that make driver run the test files in srcs with vitest, plus the env they need and the data that is not in present yet. browser, when set, holds the data, env and target_compatible_with of the browser."""
    env = dict(kwargs.get("env") or {})
    env["DX_VITEST_SRCS"] = " ".join(["$(rlocationpaths %s)" % src for src in srcs])
    data = [node_modules + "/vitest"]
    if config != None:
        env["DX_VITEST_CONFIG"] = "$(rlocationpaths %s)" % config
        data.append(config)
    attrs = {"entry_point": driver, "patch_node_fs": False}
    if browser != None:
        env.update(browser.env)
        data = data + browser.data
        attrs["no_copy_to_bin"] = browser.no_copy

        # Why: each test file starts a bundler and a browser, and many at once outlast the 60 s of a small test.
        kwargs.setdefault("size", "medium")
        kwargs["target_compatible_with"] = (kwargs.pop("target_compatible_with", None) or []) + browser.target_compatible_with
    chdir = _node_test_chdir(package_json_label, kwargs)
    if chdir != None:
        attrs["chdir"] = chdir
    known = [] if type(present) == "select" else [native.package_relative_label(label) for label in present]
    return struct(attrs = attrs, env = env, data = [label for label in data if native.package_relative_label(label) not in known])

def node_test_inputs(runner, node_modules, package_json):
    """Returns node_modules and package_json, with those of the root package for a jest or vitest test that sets none."""
    if runner == "node":
        return struct(node_modules = node_modules, package_json = package_json)
    return struct(
        node_modules = ROOT_NODE_MODULES if node_modules == None else node_modules,
        package_json = _ROOT_PACKAGE_JSON if package_json == None else package_json,
    )

def node_test_runner_rejection(kind, name, runner, node_modules, main, kwargs, browser = False):
    """Returns the rejection for a bad runner or runner arguments, or None."""
    target = "{} //{}:{}".format(kind, native.package_name(), name)
    if runner not in _RUNNERS:
        return target + ' runner must be "jest", "node" or "vitest", got "' + str(runner) + '".'
    if runner != "node" and main != None:
        return target + ' with runner = "' + runner + '" runs ' + runner + '; set runner = "node" to use main.'
    if browser and runner != "vitest":
        return target + ' with runner = "' + runner + '" has no browser mode; `browser` needs runner = "vitest".'
    if runner == "vitest":
        for key in _JEST_ONLY_KEYS:
            if key in kwargs:
                return target + ' with runner = "vitest" runs vitest; `' + key + '` needs runner = "jest".'
        return None
    if runner == "jest":
        if kwargs.get("auto_configure_reporters", True) == False:
            return target + ' with runner = "jest" keeps the standard reporters; set runner = "node" for a custom runner.'
        return None
    if main == None:
        return target + ' with runner = "node" needs main.'
    if node_modules != None:
        return target + ' with runner = "node" runs plain Node; `node_modules` needs runner = "jest" or "vitest".'
    if "config" in kwargs:
        return target + ' with runner = "node" runs plain Node; `config` needs runner = "jest" or "vitest".'
    for key in _JEST_ONLY_KEYS:
        if key in kwargs:
            return target + ' with runner = "node" runs plain Node; `' + key + '` needs runner = "jest".'
    return None

def node_fixed_runner_rejection(kind, name, runner, node_modules, kwargs):
    """Returns the rejection for bad runner arguments of a macro that sets the runner itself, or None."""
    target = "{} //{}:{}".format(kind, native.package_name(), name)
    if runner == "jest":
        if node_modules == None:
            return target + " needs node_modules."
        if "config" in kwargs:
            return target + " sets `config` itself."
        if kwargs.get("auto_configure_reporters", True) == False:
            return target + " keeps the standard reporters."
        return None
    for key in ["config"] + _JEST_ONLY_KEYS:
        if key in kwargs:
            return target + " runs plain Node and takes no `" + key + "`."
    return None

def node_test_env(env_inherit):
    """Computes the effective test-runtime inherited environment."""
    env = list(env_inherit) if env_inherit != None else []
    if "TESTBRIDGE_TEST_ONLY" not in env:
        env.append("TESTBRIDGE_TEST_ONLY")
    return env

_COMPONENT_EXTENSIONS = ["astro", "mdx", "svelte", "vue"]

def node_test_forward_rule(what, allow_files, quality_specs, extra_attrs = {}):
    """Creates the test forwarder rule for one Node test wrapper family."""

    def _impl(ctx):
        return [
            dx_symlink_default_info(ctx, what),
            dx_run_environment(ctx, ctx.attr.upstream[RunEnvironmentInfo] if RunEnvironmentInfo in ctx.attr.upstream else None),
            dx_quality_sources(ctx.files.srcs, quality_specs, str(ctx.label)),
            coverage_common.instrumented_files_info(
                ctx,
                source_attributes = ["data"],
                dependency_attributes = ["upstream"],
                extensions = _COMPONENT_EXTENSIONS,
            ),
        ] + dx_forwarded_quiet(ctx.attr.upstream, [OutputGroupInfo]) + dx_test_resources_execution_info(ctx)

    return rule(
        implementation = _impl,
        test = True,
        cfg = moved_platform_transition(),
        provides = [DefaultInfo, RunEnvironmentInfo, QualitySourcesInfo],
        attrs = dx_forward_attrs(
            allow_files = allow_files,
            upstream_providers = [[DefaultInfo]],
            extra_attrs = dx_lcov_merger_attr() | dx_forward_data_attr() | dx_run_env_attrs() | dx_test_resources_attr() | PLATFORMS_ATTRS | extra_attrs,
        ),
    )

def node_test_upstream_data(upstream_data, package_json, label_key):
    """Returns upstream data plus package_json when set."""
    data = dx_list(upstream_data)
    if package_json == None:
        return data
    if type(package_json) != "string" and type(package_json) != "Label":
        fail("package_json must be a single label string, got %s: %r" % (type(package_json), package_json))
    if type(data) == "select":
        return data + [package_json]
    key = label_key(package_json)
    for item in data:
        if label_key(item) == key:
            return data
    return data + [package_json]

def node_test_wrap_args(name, srcs, upstream_data, package_json, upstream_attrs, env_inherit, kwargs):
    """Returns the dx_wrap_test arguments for one Node test."""
    label_error = dx_args_label_error(
        name,
        kwargs.get("args"),
        dx_list(srcs) + dx_list(upstream_data),
        {"deps": kwargs.get("deps"), "tools": kwargs.get("tools")},
    )
    if label_error != None:
        fail(label_error)
    data = node_test_upstream_data(upstream_data, package_json, native.package_relative_label)
    upstream_kwargs = upstream_attrs | kwargs | {"data": data}
    upstream_kwargs.pop("testonly", None)
    forward = {"data": data} if "args" in kwargs or "env" in kwargs else {}
    return struct(
        upstream_kwargs = upstream_kwargs,
        kwargs = kwargs | {"env_inherit": node_test_env(env_inherit)},
        extra_forward_kwargs = forward,
    )
