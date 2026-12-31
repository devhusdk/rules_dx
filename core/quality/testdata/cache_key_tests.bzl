"""Tests that real quality actions carry no workspace path or volatile env in their cache key and stay remote-cacheable."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//avro:defs.bzl", "AvroInfo")
load("//capnproto:defs.bzl", "CapnprotoInfo")
load("//core:resources.bzl", "dx_quality_worker_resources")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//core/quality:native_config.bzl", "DxNativeConfigInfo")
load("//core/quality:real_core.bzl", "quality_execution_requirements", "real_make_bundle_aspect")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")
load("//core/testing:test_configs.bzl", "TEST_CONFIGS")
load("//rust/private/quality:rust.bzl", _RUST_MEMBER = "MEMBER")
load("//thrift:defs.bzl", "ThriftInfo")
load(":all_languages.bzl", "real_avro_lint_aspect", "real_capnp_lint_aspect", "real_cmake_lint_aspect", "real_dotnet_lint_aspect", "real_erlang_typecheck_aspect", "real_format_aspect", "real_js_graphql_eslint_typecheck_aspect", "real_jsonnet_format_aspect", "real_jvm_format_aspect", "real_jvm_lint_aspect", "real_kubernetes_lint_aspect", "real_latex_lint_aspect", "real_lint_aspect", "real_lua_lint_aspect", "real_nix_lint_aspect", "real_python_format_aspect", "real_python_lint_aspect", "real_rego_typecheck_aspect", "real_rust_format_aspect", "real_rust_lint_aspect", "real_rust_typecheck_aspect", "real_sql_format_aspect", "real_sql_lint_aspect", "real_terraform_typecheck_aspect", "real_text_lint_aspect", "real_thrift_lint_aspect", "real_typecheck_aspect", "real_typst_format_aspect", "real_xml_lint_aspect")
load(":request_args.bzl", "action_requests", "config_free", "quality_requests")

visibility("private")

_SHARED = {str(Label(flag)): value for flag, value in TEST_CONFIGS["shared"].items()}

def _typecheck_policy(family):
    """The shared test config with a policy that runs only the family's typecheck."""
    return dict(_SHARED, **{str(Label("//config:workspace")): str(Label("//core/quality/tests/fixtures/consumer_policy:typecheck_%s_policy" % family))})

_WORKSPACE = {str(Label(flag)): value for flag, value in TEST_CONFIGS["workspace"].items()}

_DEFAULT = {str(Label(flag)): value for flag, value in TEST_CONFIGS["default"].items()}

_VOLATILE = ["/home/", "/Users/", "/tmp/", "/var/", "execroot", "sandbox"]

def _volatile(text):
    """Returns the volatile markers in text, plus a leading slash for an absolute path."""
    found = [marker for marker in _VOLATILE if marker in text]
    return found + (["/"] if text.startswith("/") else [])

def _cache_key_impl(env, target):
    """Checks every DxRealQuality, plan and parse action is a cacheable worker with an empty env and relative argv, the request in it included."""
    actions = target.actions
    quality = [a for a in actions if a.mnemonic.startswith("DxRealQuality") or a.mnemonic in ["DxQualityPlan", "DxQualityParse"]]
    asserts.true(env, len(quality) > 0, "no DxRealQuality action on the target")
    for action in quality:
        info = action.execution_info
        asserts.equals(env, [], [tag for tag in _CACHE_SKIPS if tag in info], "%s skips the remote cache" % action.mnemonic)
        asserts.equals(env, "1", info.get("supports-workers"), "%s does not run as a worker" % action.mnemonic)
        asserts.equals(env, {}, dict(action.env or {}), "%s sets env" % action.mnemonic)
        for arg in action.argv:
            asserts.equals(env, [], _volatile(arg), "%s argv holds an absolute or volatile path: %s" % (action.mnemonic, arg))
    asserts.true(env, len(quality_requests(actions)) > 0, "no action on the target carries a request")

_CACHE_SKIPS = ["local", "no-cache", "no-remote", "no-remote-cache"]

_FORMAT_BUNDLE = real_make_bundle_aspect("format", [_RUST_MEMBER])
_LINT_BUNDLE = real_make_bundle_aspect("lint", [_RUST_MEMBER, _TEXT_MEMBER])

quality_cache_key_test = target_test(
    _cache_key_impl,
    extra_target_under_test_aspects = [_FORMAT_BUNDLE, _LINT_BUNDLE],
)

quality_cache_key_shared_test = target_test(
    _cache_key_impl,
    extra_target_under_test_aspects = [real_format_aspect, real_lint_aspect],
    config_settings = _SHARED,
)

def quality_requirements_test(name):
    """Declares the test that plan, exec, hosted exec and parse actions use the remote cache and run as workers, a hosted exec is singleplex, and plan and parse reserve no resources."""
    checks = []
    for kind in ["plan", "exec", "hosted", "parse"]:
        requirements = quality_execution_requirements(kind)
        checks.append(expect_equal(kind + " skips the remote cache", [tag for tag in _CACHE_SKIPS if tag in requirements], []))
    for kind in ["plan", "exec", "hosted", "parse"]:
        checks.append(expect_equal(kind + " runs as a worker", quality_execution_requirements(kind).get("supports-workers"), "1"))
    checks.append(expect_equal("a hosted exec, whose tools share its JVM, is singleplex", quality_execution_requirements("hosted").get("supports-multiplex-workers"), None))
    for os_name in ["linux", "osx", "windows"]:
        checks.append(expect_equal("plan and parse reserve local resources on " + os_name, dx_quality_worker_resources(os_name, 1 << 30), {"cpu": 0, "memory": 0}))
    starlark_test(name = name, mode = "unit", checks = checks)

_PIPELINE_BINARIES = ["quality_parse", "quality_plan"]

_EXEC_BINARY = Label("//core/quality/exec:quality_exec")

_RUNNER_PACKAGES = ["core/quality/adapter", "core/quality/request", "core/quality/live", "core/quality/plan", "cli"]

def _runner_owned(file):
    """Returns whether file comes from the request reader, the runner, its adapters or a cli crate."""
    if not file.owner or file.owner.workspace_name:
        return False
    package = file.owner.package
    return len([p for p in _RUNNER_PACKAGES if package == p or package.startswith(p + "/")]) > 0

def _basenames(files):
    return [f.basename for f in files.to_list()]

def _shard(plan, actions):
    """Returns the exec mnemonics a plan feeds the tools its requests run and whether they take unsafe fixes, which together name one run of a shard."""
    plan_file = _basenames(plan.outputs)[0]
    execs = sorted([a.mnemonic for a in actions if a.mnemonic.startswith("DxRealQuality") and plan_file in _basenames(a.inputs)])
    docs = [request.doc for request in action_requests(plan)]
    tools = sorted([tool for doc in docs for tool in doc["tools"]])
    return (execs, tools, any([doc.get("unsafe_fixes", False) for doc in docs]))

def _runfiles_trees(action):
    """Returns the runfiles trees an action stages, which only the tools it declares bring."""
    return [f for f in action.inputs.to_list() if f.path.endswith(".runfiles")]

def _check_plan_inputs(env, plan, parse, action, runtime):
    """Checks the plan and parse leave the source binaries and runtime files they never open to the exec action and list every generated input of it but its tools' runfiles trees, so path mapping treats both alike."""
    trees = _runfiles_trees(action)
    staged = [f for f in action.inputs.to_list() if f not in trees]
    plan_outputs = plan.outputs.to_list()
    binaries = [config_free(tool["binary"]) for request in action_requests(plan) for tool in request.doc["tools"].values() if tool.get("binary")]
    paths = {config_free(f.path): None for f in staged}
    asserts.equals(env, [], [path for path in binaries if path not in paths], "%s does not stage the tools it launches" % action.mnemonic)
    for step in [plan, parse]:
        inputs = {f: None for f in step.inputs.to_list()}
        asserts.equals(env, [], [f.path for f in staged if not f.is_source and f not in inputs and f not in plan_outputs and f.owner != _EXEC_BINARY], "%s stages generated files its %s does not list" % (action.mnemonic, step.mnemonic))
        asserts.equals(env, [], [f.path for f in inputs if f.is_source and (f.path in binaries or [marker for marker in runtime if marker in f.basename])], "the %s of %s stages tool files it never opens" % (step.mnemonic, action.mnemonic))
        asserts.equals(env, [], [f.path for f in trees if f in inputs], "%s declares the tools of %s, so its worker serves no other tool" % (step.mnemonic, action.mnemonic))

def _exec_key_impl(ctx):
    """Checks a split shard's exec action keys on its plans and quality_exec, never on the request, the runner, its adapters or cli crates, its plan on no tool file it only names, and its plan and parse on none of the tools it launches."""
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    actions = target.actions
    plans = [a for a in actions if a.mnemonic == "DxQualityPlan"]
    parses = [a for a in actions if a.mnemonic == "DxQualityParse" and not action_requests(a)]
    asserts.true(env, len(plans) > 0, "no DxQualityPlan action on the target")
    shards = [_shard(plan, actions) for plan in plans]
    asserts.equals(env, [], [shard for i, shard in enumerate(shards) if shard in shards[:i]], "a run of a split shard plans more than once: %s" % shards)
    asserts.equals(env, len(plans), len(parses), "every plan has one parse")
    for plan in plans:
        plan_file = _basenames(plan.outputs)[0]
        parse_plan_file = plan_file.replace("-plan.json", "-parse-plan.json")
        asserts.true(env, parse_plan_file in _basenames(plan.outputs), "%s writes no parse plan beside %s" % (plan.mnemonic, plan_file))
        execs = [a for a in actions if a.mnemonic.startswith("DxRealQuality") and plan_file in _basenames(a.inputs)]
        asserts.equals(env, 1, len(execs), "%s feeds one exec action" % plan_file)
        for action in execs:
            names = _basenames(action.inputs)
            asserts.equals(env, [], [n for n in names if n.endswith("-parse-plan.json")], "%s reads a parse plan" % action.mnemonic)
            asserts.equals(env, [], [n for n in names if n.endswith("-request.json")], "%s reads the request" % action.mnemonic)
            asserts.equals(env, [], [n for n in names if n.split(".")[0] in _PIPELINE_BINARIES], "%s keys on a plan or parse binary" % action.mnemonic)
            inputs = action.inputs.to_list()
            asserts.equals(env, [], [str(f.owner) for f in inputs if _runner_owned(f)], "%s keys on runner, adapter or cli files" % action.mnemonic)
            asserts.true(env, len([f for f in inputs if f.owner == _EXEC_BINARY]) > 0, "%s does not run quality_exec" % action.mnemonic)
            captures = _basenames(action.outputs)
            asserts.true(env, plan_file.replace("-plan.json", "-capture.json") in captures, "%s writes the capture of %s" % (action.mnemonic, plan_file))
            asserts.equals(env, [], [c for c in captures if not c.endswith("-capture.json")], "%s writes only captures" % action.mnemonic)
            for capture in captures:
                readers = [p for p in parses if capture in _basenames(p.inputs)]
                asserts.equals(env, 1, len(readers), "%s feeds one parse" % capture)
                for reader in readers:
                    names_read = _basenames(reader.inputs)
                    asserts.true(env, capture.replace("-capture.json", "-parse-plan.json") in names_read, "the parse of %s reads no parse plan" % capture)
                    _check_plan_inputs(env, plan, reader, action, getattr(ctx.attr, "runtime", []))
                    asserts.equals(env, [], [n for n in names_read if n.endswith("-plan.json") and not n.endswith("-parse-plan.json")], "the parse of %s reads an exec plan" % capture)
            for marker in getattr(ctx.attr, "runtime", []):
                asserts.true(env, len([n for n in names if marker in n]) > 0, "%s does not stage the tool runtime file %s" % (action.mnemonic, marker))
            for marker in getattr(ctx.attr, "unused", []):
                asserts.equals(env, [], [n for n in names if marker in n], "%s stages toolchain files its tool never loads" % action.mnemonic)
    return analysistest.end(env)

quality_exec_key_test = analysistest.make(
    _exec_key_impl,
    extra_target_under_test_aspects = [real_format_aspect, real_lint_aspect],
    config_settings = _SHARED,
)

quality_exec_key_family_test = analysistest.make(
    _exec_key_impl,
    extra_target_under_test_aspects = [real_jsonnet_format_aspect, real_typst_format_aspect],
    config_settings = _SHARED,
)

def _default_exec_key_test(aspect, config = _DEFAULT):
    """Makes an exec key test for one family aspect, unless config says otherwise under the default workspace policy.

    runtime names basename fragments of tool runtime files the exec action must stage, unused those it must not.
    """
    return analysistest.make(
        _exec_key_impl,
        attrs = {
            "runtime": attr.string_list(),
            "unused": attr.string_list(),
        },
        extra_target_under_test_aspects = [aspect],
        config_settings = config,
    )

quality_exec_key_python_format_test = _default_exec_key_test(real_python_format_aspect)

quality_exec_key_python_lint_test = _default_exec_key_test(real_python_lint_aspect)

quality_exec_key_rust_format_test = _default_exec_key_test(real_rust_format_aspect)

quality_exec_key_rust_lint_test = _default_exec_key_test(real_rust_lint_aspect)

quality_exec_key_xml_test = _default_exec_key_test(real_xml_lint_aspect)

quality_exec_key_lua_lint_test = _default_exec_key_test(real_lua_lint_aspect)

quality_exec_key_latex_lint_test = _default_exec_key_test(real_latex_lint_aspect, _SHARED)

quality_exec_key_nix_lint_test = _default_exec_key_test(real_nix_lint_aspect)

quality_exec_key_workspace_test = analysistest.make(
    _exec_key_impl,
    extra_target_under_test_aspects = [real_format_aspect, real_lint_aspect, real_text_lint_aspect],
    config_settings = _WORKSPACE,
)

def _startup_args(action):
    """Returns the arguments of an exec action before the lines of its param file, which key its worker."""
    lines = [index for index, arg in enumerate(action.argv) if arg == "--plan" or arg.startswith("exec=")]
    return action.argv[1:lines[0]]

def _exec_workers_impl(env, target):
    """Checks two exec actions have the same startup arguments exactly when they launch the same tools, and that no argument names a configuration."""
    runs = []
    for plan in target.actions:
        if plan.mnemonic != "DxQualityPlan":
            continue
        plan_file = _basenames(plan.outputs)[0]
        tools = _shard(plan, target.actions)[1]
        for action in target.actions:
            if action.mnemonic.startswith("DxRealQuality") and plan_file in _basenames(action.inputs):
                runs.append((tools, _startup_args(action)))
    asserts.equals(env, sorted(env.ctx.attr.launches), sorted([tool for tools, _ in runs for tool in tools]), "the tools of the exec actions")
    for index, (tools, args) in enumerate(runs):
        asserts.equals(env, [], [arg for arg in args if "bazel-out/" in arg or _volatile(arg)], "the workers of %s start with a path of one configuration or machine" % tools)
        for other_tools, other_args in runs[:index]:
            asserts.equals(env, tools == other_tools, args == other_args, "%s and %s share workers only when they launch the same tools: %s and %s" % (tools, other_tools, args, other_args))

quality_exec_workers_test = target_test(
    _exec_workers_impl,
    attrs = {"launches": attr.string_list(doc = "The tool of each exec action, named once per action that launches it.")},
    extra_target_under_test_aspects = [real_cmake_lint_aspect, real_jvm_format_aspect, real_jvm_lint_aspect, real_sql_format_aspect, real_sql_lint_aspect],
    config_settings = _DEFAULT,
)

_STEP_BINARIES = {
    "parse": Label("//core/quality/parse:quality_parse"),
    "parse-reports": Label("//core/quality/parse:quality_parse"),
    "plan": Label("//core/quality/plan:quality_plan"),
}

def _pipeline_owned(file):
    """Returns whether file comes from a package of a quality action's code: any under //cli or //core/quality that is not tool configuration or a fixture."""
    if not file.owner or file.owner.workspace_name:
        return False
    package = file.owner.package + "/"
    return package.startswith(("cli/", "core/quality/")) and not package.startswith(("core/quality/configs/", "core/quality/testdata/"))

def _step(action):
    """Names the step an action is when it launches no tool, or returns None."""
    if action.mnemonic == "DxQualityPlan":
        return "plan"
    if action.mnemonic == "DxQualityParse":
        return "parse-reports" if action_requests(action) else "parse"
    return None

def _step_key_impl(env, target):
    """Checks a plan action, the parse of a capture and the parse of upstream diagnostics each key on their own binary and no other code of the pipeline; crate_allowlist_test checks what each binary links."""
    steps = {}
    for action in target.actions:
        step = _step(action)
        if step:
            steps.setdefault(step, []).append(action)
    asserts.equals(env, sorted(_STEP_BINARIES), sorted(steps), "the target runs every step")
    for (step, actions) in steps.items():
        for action in actions:
            owners = {str(f.owner): None for f in action.inputs.to_list() if _pipeline_owned(f)}
            asserts.equals(env, [str(_STEP_BINARIES[step])], sorted(owners), "the %s action keys on other code than its binary" % step)

quality_step_key_test = target_test(
    _step_key_impl,
    extra_target_under_test_aspects = [real_rust_format_aspect, real_rust_typecheck_aspect],
    config_settings = _DEFAULT,
)

def _runner_only_impl(env, target):
    """Checks the typecheck shard runs as one plan, one exec and one parse action."""
    mnemonics = [a.mnemonic for a in target.actions]
    asserts.equals(env, 1, len([m for m in mnemonics if m == "DxQualityPlan"]), "one plan action: %s" % mnemonics)
    asserts.equals(env, 1, len([m for m in mnemonics if m == "DxQualityParse"]), "one parse action: %s" % mnemonics)
    asserts.equals(env, 1, len([m for m in mnemonics if m == "DxRealQualityTypecheck"]), "one exec action between plan and parse: %s" % mnemonics)

def _typecheck_split_test(aspect, config):
    """Builds the split typecheck test for one aspect and config."""
    return target_test(
        _runner_only_impl,
        extra_target_under_test_aspects = [aspect],
        config_settings = config,
    )

quality_typecheck_runner_test = _typecheck_split_test(real_typecheck_aspect, _typecheck_policy("schemas"))

quality_typecheck_split_erlang_test = _typecheck_split_test(real_erlang_typecheck_aspect, _typecheck_policy("erlang"))

quality_typecheck_split_graphql_test = _typecheck_split_test(real_js_graphql_eslint_typecheck_aspect, _typecheck_policy("graphql"))

quality_typecheck_split_rego_test = _typecheck_split_test(real_rego_typecheck_aspect, _typecheck_policy("rego"))

quality_typecheck_split_terraform_test = _typecheck_split_test(real_terraform_typecheck_aspect, _typecheck_policy("terraform"))

def _parse_inputs_impl(ctx):
    """Checks the parse action lists every resolve file and resolve list the exec action stages, as the parse reads them to place findings."""
    env = analysistest.begin(ctx)
    actions = analysistest.target_under_test(env).actions
    parses = [a for a in actions if a.mnemonic == "DxQualityParse"]
    execs = [a for a in actions if a.mnemonic.startswith("DxRealQuality")]
    asserts.equals(env, 1, len(parses), "one parse action")
    asserts.equals(env, 1, len(execs), "one exec action")
    wanted = [f for f in execs[0].inputs.to_list() if "-resolves-" in f.basename or f.basename == ctx.attr.resolved]
    asserts.true(env, len([f for f in wanted if f.basename == ctx.attr.resolved]) > 0, "exec stages no %s, so the test checks nothing" % ctx.attr.resolved)
    known = [f.path for f in parses[0].inputs.to_list()]
    asserts.equals(env, [], [f.path for f in wanted if f.path not in known], "parse does not list the resolves the exec stages")
    return analysistest.end(env)

quality_parse_inputs_capnp_test = analysistest.make(
    _parse_inputs_impl,
    attrs = {"resolved": attr.string(mandatory = True)},
    extra_target_under_test_aspects = [real_capnp_lint_aspect],
    config_settings = _DEFAULT,
)

def _plan_tool_files_impl(ctx):
    """Checks the plan and parse actions list every tool file the request stages, as the plan reads them and a delegated stage names its reports among them."""
    env = analysistest.begin(ctx)
    actions = analysistest.target_under_test(env).actions
    plans = [a for a in actions if a.mnemonic == "DxQualityPlan"]
    asserts.equals(env, 1, len(plans), "one plan action")
    if len(plans) != 1:
        return analysistest.end(env)
    inputs = plans[0].inputs.to_list()
    docs = [request.doc for request in action_requests(plans[0])]
    asserts.equals(env, 1, len(docs), "the plan carries one request")
    staged = [config_free(entry["exec"]) for doc in docs for tool in doc["tools"].values() for entry in tool["files"]]
    known = [config_free(f.path) for f in inputs]
    asserts.equals(env, [], [path for path in staged if path not in known], "plan does not list the tool files it stages")
    short = [f.short_path for f in inputs]
    want = [f.short_path for f in ctx.attr.config[DxNativeConfigInfo].closure.to_list()] if ctx.attr.config else []
    asserts.equals(env, [], [path for path in want if path not in short], "plan does not list the config files it stages")
    asserts.true(env, len(staged) > 1, "request stages at most one tool file, so the test checks little")
    parses = [a for a in actions if a.mnemonic == "DxQualityParse"]
    asserts.true(env, len(parses) > 0, "no parse action")
    for parse in parses:
        parsed = [config_free(f.path) for f in parse.inputs.to_list()]
        asserts.equals(env, [], [path for path in staged if path not in parsed], "parse does not list the tool files a plan can name")
    return analysistest.end(env)

def _plan_tool_files_test(aspect, config):
    return analysistest.make(
        _plan_tool_files_impl,
        attrs = {"config": attr.label(providers = [DxNativeConfigInfo])},
        extra_target_under_test_aspects = [aspect],
        config_settings = config,
    )

quality_plan_tool_files_kubernetes_test = _plan_tool_files_test(real_kubernetes_lint_aspect, _DEFAULT)

quality_plan_tool_files_dotnet_test = _plan_tool_files_test(real_dotnet_lint_aspect, _SHARED)

def _import_paths(target, kind):
    """The import paths the flattened closure staged before resolve lists took over."""
    if kind == "capnp":
        return [i.path for i in target[CapnprotoInfo].transitive_imports.to_list()]
    if kind == "thrift":
        return [i.path for i in target[ThriftInfo].transitive_imports.to_list()]
    return [f.short_path for f in target[AvroInfo].transitive_srcs.to_list() if ".." not in f.short_path.split("/")]

def _strip_root(line, roots):
    """Drops the longest stage root that prefixes the workspace side of a resolve line, either side in any configuration."""
    listed = config_free(line.split("\t")[0])
    for root in sorted([config_free(root) for root in roots], key = len, reverse = True):
        if listed.startswith(root + "/"):
            return listed[len(root) + 1:]
    return listed

def _closure_resolves_impl(ctx):
    """Checks a two-level closure reaches the runner as resolve lists, not flattened resolves."""
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    requests = quality_requests(target.actions)
    asserts.true(env, len(requests) > 0, "no action on the target carries a request")
    for request in requests:
        asserts.equals(env, [], request.doc.get("resolves", []), "request carries flattened resolves")
    resolves = [(request, request.doc["resolve_lists"][0]) for request in requests if request.doc.get("resolve_lists")]
    asserts.equals(env, 1, len(resolves), "one request with a resolve list")
    if len(resolves) != 1:
        return analysistest.end(env)
    (request, entry) = resolves[0]
    roots = [line for line in request.lists.get(entry.get("strip_roots"), []) if line]
    lines = [line for line in request.lists[entry["list"]] if line]
    got = sorted([_strip_root(line, roots) for line in lines])
    asserts.equals(env, sorted(_import_paths(target, ctx.attr.kind)), got, "resolve list does not match the old closure")
    return analysistest.end(env)

def _closure_resolves_test(aspect):
    return analysistest.make(
        _closure_resolves_impl,
        attrs = {"kind": attr.string(mandatory = True)},
        extra_target_under_test_aspects = [aspect],
        config_settings = _DEFAULT,
    )

quality_closure_resolves_capnp_test = _closure_resolves_test(real_capnp_lint_aspect)

quality_closure_resolves_thrift_test = _closure_resolves_test(real_thrift_lint_aspect)

quality_closure_resolves_avro_test = _closure_resolves_test(real_avro_lint_aspect)
