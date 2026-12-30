"""Wrapper-contract tests for the JavaScript wrappers (item 2)."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:conformance.bzl", "dx_wrapper_contract_tests")
load("//core:node_test.bzl", "node_fixed_runner_rejection", "node_jest_upstream_attrs", "node_test_env", "node_test_inputs", "node_test_upstream_data", "node_test_wrap_args")
load("//core:wrapper.bzl", "dx_args_label_error", "dx_args_label_references")
load("//core/testing:defs.bzl", "expect_equal", "target_test")
load("//javascript/private:defs.bzl", "javascript_binary_rejection", "javascript_binary_upstream_data", "javascript_library_types", "javascript_test_rejection")

visibility(["//..."])

def _wrap_args(kwargs):
    return node_test_wrap_args("t", ["a.js"], ["a.js"], None, {}, None, kwargs)

def _jest_kwargs_after_attrs():
    kwargs = {"fixed_args": ["--ci"], "size": "small"}
    node_jest_upstream_attrs("//:nm", kwargs)
    return kwargs

def javascript_wrapper_contract_tests(name):
    """Instantiates JavaScript wrapper contract tests."""
    dx_wrapper_contract_tests(
        name,
        extra_checks = [
            expect_equal(
                "a library gives its JavaScript files to tsc once, next to the types it sets",
                [
                    javascript_library_types(["a.js", "b.mjs", "c.css", "d.json"], None),
                    javascript_library_types(["a.js", "b.jsx"], ["a.js", "a.d.ts"]),
                    javascript_library_types(["c.css"], None),
                ],
                [["a.js", "b.mjs"], ["a.js", "a.d.ts", "b.jsx"], []],
            ),
            expect_equal(
                "binary rejects entry_point",
                javascript_binary_rejection({"entry_point": "main.js"}),
                "javascript_binary sets entry_point from main; set main instead of entry_point.",
            ),
            expect_equal(
                "binary with ordinary kwargs is clean",
                javascript_binary_rejection({"args": ["--x"], "data": ["a.txt"]}),
                None,
            ),
            expect_equal(
                "unknown runner is rejected",
                javascript_test_rejection("t", "mocha", "//:nm", None, {}),
                "javascript_test //javascript/tests:t runner must be \"jest\", \"node\" or \"vitest\", got \"mocha\".",
            ),
            expect_equal(
                "jest and vitest use the npm packages and manifest of the root package unless set",
                [
                    node_test_inputs("jest", None, None),
                    node_test_inputs("vitest", None, None),
                    node_test_inputs("jest", "//web:node_modules", None),
                    node_test_inputs("jest", None, "//web:package_json"),
                ],
                [
                    struct(node_modules = "//:node_modules", package_json = "//:package_json"),
                    struct(node_modules = "//:node_modules", package_json = "//:package_json"),
                    struct(node_modules = "//web:node_modules", package_json = "//:package_json"),
                    struct(node_modules = "//:node_modules", package_json = "//web:package_json"),
                ],
            ),
            expect_equal(
                "plain Node gets no npm packages or manifest by default",
                node_test_inputs("node", None, None),
                struct(node_modules = None, package_json = None),
            ),
            expect_equal(
                "jest without node_modules is clean",
                javascript_test_rejection("t", "jest", None, None, {}),
                None,
            ),
            expect_equal(
                "jest rejects main",
                javascript_test_rejection("t", "jest", "//:nm", "main.js", {}),
                "javascript_test //javascript/tests:t with runner = \"jest\" runs jest; set runner = \"node\" to use main.",
            ),
            expect_equal(
                "jest rejects disabled reporters",
                javascript_test_rejection("t", "jest", "//:nm", None, {"auto_configure_reporters": False}),
                "javascript_test //javascript/tests:t with runner = \"jest\" keeps the standard reporters; set runner = \"node\" for a custom runner.",
            ),
            expect_equal(
                "vitest rejects main and the attributes of jest",
                [
                    javascript_test_rejection("t", "vitest", None, main, kwargs)
                    for main, kwargs in [(None, {"config": "vitest.config.js"}), ("main.js", {}), (None, {"snapshots": True})]
                ],
                [
                    None,
                    "javascript_test //javascript/tests:t with runner = \"vitest\" runs vitest; set runner = \"node\" to use main.",
                    "javascript_test //javascript/tests:t with runner = \"vitest\" runs vitest; `snapshots` needs runner = \"jest\".",
                ],
            ),
            expect_equal(
                "only vitest has a browser mode",
                [javascript_test_rejection("t", runner, None, None, {}, True) for runner in ["jest", "vitest"]],
                [
                    "javascript_test //javascript/tests:t with runner = \"jest\" has no browser mode; `browser` needs runner = \"vitest\".",
                    None,
                ],
            ),
            expect_equal(
                "node needs main",
                javascript_test_rejection("t", "node", None, None, {}),
                "javascript_test //javascript/tests:t with runner = \"node\" needs main.",
            ),
            expect_equal(
                "node rejects node_modules",
                javascript_test_rejection("t", "node", "//:nm", "main.js", {}),
                "javascript_test //javascript/tests:t with runner = \"node\" runs plain Node; `node_modules` needs runner = \"jest\" or \"vitest\".",
            ),
            expect_equal(
                "node rejects the jest config",
                javascript_test_rejection("t", "node", None, "main.js", {"config": "jest.config.cjs"}),
                "javascript_test //javascript/tests:t with runner = \"node\" runs plain Node; `config` needs runner = \"jest\" or \"vitest\".",
            ),
            expect_equal(
                "a macro that always runs jest names itself",
                [
                    node_fixed_runner_rejection("vue_test", "t", "jest", node_modules, kwargs)
                    for node_modules, kwargs in [(None, {}), ("//:nm", {"config": "jest.config.cjs"}), ("//:nm", {"auto_configure_reporters": False}), ("//:nm", {"snapshots": True})]
                ],
                [
                    "vue_test //javascript/tests:t needs node_modules.",
                    "vue_test //javascript/tests:t sets `config` itself.",
                    "vue_test //javascript/tests:t keeps the standard reporters.",
                    None,
                ],
            ),
            expect_equal(
                "a macro that always runs plain Node names itself",
                [
                    node_fixed_runner_rejection("javascript_bench", "t", "node", "//:nm", kwargs)
                    for kwargs in [{"config": "jest.config.cjs"}, {"env": {"A": "1"}}]
                ],
                [
                    "javascript_bench //javascript/tests:t runs plain Node and takes no `config`.",
                    None,
                ],
            ),
            expect_equal(
                "jest with ordinary kwargs is clean",
                javascript_test_rejection("t", "jest", "//:nm", None, {"config": "jest.config.cjs", "snapshots": False, "auto_configure_reporters": True}),
                None,
            ),
            expect_equal(
                "node with ordinary kwargs is clean",
                javascript_test_rejection("t", "node", None, "main.js", {"node_options": ["--experimental-vm-modules"], "env": {"DX_PLAIN": "1"}}),
                None,
            ),
            expect_equal(
                "wrap args drop testonly",
                "testonly" in _wrap_args({"testonly": True, "size": "medium"}).upstream_kwargs,
                False,
            ),
            expect_equal(
                "wrap args keep size",
                _wrap_args({"size": "medium"}).upstream_kwargs["size"],
                "medium",
            ),
            expect_equal(
                "wrap args keep aspect_hints",
                _wrap_args({"aspect_hints": ["x"]}).upstream_kwargs["aspect_hints"],
                ["x"],
            ),
            expect_equal(
                "wrap args inherit TESTBRIDGE_TEST_ONLY",
                _wrap_args({}).kwargs["env_inherit"],
                ["TESTBRIDGE_TEST_ONLY"],
            ),
            expect_equal(
                "forwarder data is unset without args or env",
                _wrap_args({}).extra_forward_kwargs,
                {},
            ),
            expect_equal(
                "forwarder data is set with args",
                _wrap_args({"args": ["--x"]}).extra_forward_kwargs,
                {"data": ["a.js"]},
            ),
            expect_equal(
                "forwarder data is set with env",
                _wrap_args({"env": {"A": "1"}}).extra_forward_kwargs,
                {"data": ["a.js"]},
            ),
            expect_equal(
                "jest attrs take fixed_args out of kwargs",
                _jest_kwargs_after_attrs(),
                {"size": "small"},
            ),
            expect_equal(
                "unset package_json adds no manifest",
                node_test_upstream_data(["a.js"], None, native.package_relative_label),
                ["a.js"],
            ),
            expect_equal(
                "set package_json is appended",
                node_test_upstream_data(["a.js"], "//:package_json", native.package_relative_label),
                ["a.js", "//:package_json"],
            ),
            expect_equal(
                "package_json already in data is not added twice",
                node_test_upstream_data(["a.js", "//:package_json"], "//:package_json", native.package_relative_label),
                ["a.js", "//:package_json"],
            ),
            expect_equal(
                "relative and absolute spellings of one manifest are not added twice",
                node_test_upstream_data(["a.js", "//javascript/tests:package_json"], ":package_json", native.package_relative_label),
                ["a.js", "//javascript/tests:package_json"],
            ),
            expect_equal(
                "package_json is appended to select data",
                str(node_test_upstream_data(select({"//conditions:default": ["a.js"]}), "//:package_json", native.package_relative_label)),
                str(select({"//conditions:default": ["a.js"]}) + ["//:package_json"]),
            ),
            expect_equal(
                "missing env gains the filter channel",
                node_test_env(None),
                ["TESTBRIDGE_TEST_ONLY"],
            ),
            expect_equal(
                "caller env keeps entries and gains the filter channel",
                node_test_env(["FOO"]),
                ["FOO", "TESTBRIDGE_TEST_ONLY"],
            ),
            expect_equal(
                "present filter channel is not duplicated",
                node_test_env(["FOO", "TESTBRIDGE_TEST_ONLY"]),
                ["FOO", "TESTBRIDGE_TEST_ONLY"],
            ),
            expect_equal(
                "thin binary keeps upstream data unchanged",
                javascript_binary_upstream_data([], [":main"]),
                [":main"],
            ),
            expect_equal(
                "thin binary with no data stays empty",
                javascript_binary_upstream_data([], None),
                [],
            ),
            expect_equal(
                "ordinary binary srcs ride upstream as data",
                javascript_binary_upstream_data(["app.js"], [":hello_lib"]),
                ["app.js", ":hello_lib"],
            ),
            expect_equal(
                "ordinary binary srcs without data become data",
                javascript_binary_upstream_data(["app.js"], None),
                ["app.js"],
            ),
            expect_equal(
                "args scan finds location-style labels",
                dx_args_label_references(["--a=$(rootpath :x)", "$(rootpaths //p:y) $(execpath @r//:z)", "$(PATH)", "plain"]),
                [":x", "//p:y", "@r//:z"],
            ),
            expect_equal(
                "args scan finds the legacy location functions",
                dx_args_label_references(["$(%s :x)" % "location", "$(%s //p:y :z)" % "locations"]),
                [":x", "//p:y", ":z"],
            ),
            expect_equal(
                "legacy location label only in tools is an error naming tools",
                dx_args_label_error("t", ["$(%s //javascript/tests:d)" % "location"], [":a.js"], {"deps": [], "tools": [":d"]}),
                "t: args names //javascript/tests:d, which is only in tools; add it to data",
            ),
            expect_equal(
                "label only in deps is an error naming deps",
                dx_args_label_error("t", ["$(rootpath :d)"], [":a.js"], {"deps": [":d"], "tools": None}),
                "t: args names :d, which is only in deps; add it to data",
            ),
            expect_equal(
                "label only in tools is an error naming tools",
                dx_args_label_error("t", ["$(execpath //javascript/tests:d)"], [":a.js"], {"deps": [], "tools": [":d"]}),
                "t: args names //javascript/tests:d, which is only in tools; add it to data",
            ),
            expect_equal(
                "label also in data is accepted",
                dx_args_label_error("t", ["$(rootpath :d)"], [":a.js", "//javascript/tests:d"], {"deps": [":d"]}),
                None,
            ),
            expect_equal(
                "select args are left to Bazel",
                dx_args_label_error("t", select({"//conditions:default": ["$(rootpath :d)"]}), [], {"deps": [":d"]}),
                None,
            ),
            expect_equal(
                "select data may hold the label",
                dx_args_label_error("t", ["$(rootpath :d)"], select({"//conditions:default": [":d"]}), {"deps": [":d"]}),
                None,
            ),
            expect_equal(
                "no args is accepted",
                dx_args_label_error("t", None, [], {"deps": [":d"]}),
                None,
            ),
        ],
    )

def _run_environment_forward_impl(env, target):
    run_env = target[RunEnvironmentInfo]
    asserts.equals(env, "1", run_env.environment.get("FOO"))
    asserts.true(env, "TESTBRIDGE_TEST_ONLY" in run_env.inherited_environment, str(run_env.inherited_environment))

_run_environment_forward_test = target_test(_run_environment_forward_impl)

def javascript_run_environment_tests(name, target_under_test):
    """Asserts the Node forwarder merges the upstream RunEnvironmentInfo."""
    _run_environment_forward_test(name = name, size = "small", target_under_test = target_under_test)
