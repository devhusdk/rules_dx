"""Unit and analysis tests for the pub.dev publisher."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//tools/testing:analysis_actions.bzl", "sole_file_write")
load(":pub.bzl", "FLUTTER_TOOLCHAIN")
load(":validate_pub.bzl", "PUB_DEFAULT_REGISTRY_URL", "pub_name_error", "pub_registry_url_error", "pub_version_error")

visibility("private")

def pub_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "pub_name_error accepts the demo package name",
                pub_name_error("pub_demo"),
                "",
            ),
            expect_equal(
                "pub_name_error rejects an empty name",
                pub_name_error(""),
                "pub_deploy: invalid package name '': want a non-empty " +
                "name (for example 'pub_demo')",
            ),
            expect_equal(
                "pub_name_error rejects dashes and capitals",
                pub_name_error("Pub-Demo"),
                "pub_deploy: invalid package name 'Pub-Demo': want only [a-z0-9_]",
            ),
            expect_equal(
                "pub_version_error accepts prerelease versions",
                pub_version_error("1.2.3-beta.1"),
                "",
            ),
            expect_equal(
                "pub_version_error rejects version characters",
                pub_version_error("1.0;curl evil"),
                "pub_deploy: invalid version '1.0;curl evil': want " +
                "only [A-Za-z0-9._-+]",
            ),
            expect_equal(
                "pub_registry_url_error accepts the default server",
                pub_registry_url_error(PUB_DEFAULT_REGISTRY_URL),
                "",
            ),
            expect_equal(
                "pub_registry_url_error rejects plaintext URLs",
                pub_registry_url_error("http://pub.example.com"),
                "pub_deploy: invalid registry_url 'http://pub.example.com': " +
                "want an https URL so publishes never go over plaintext",
            ),
        ],
    )

_FlutterProbeInfo = provider(doc = "Whether a flutter toolchain resolves.", fields = {"present": "True when one resolves."})

def _flutter_probe_impl(ctx):
    return [_FlutterProbeInfo(present = ctx.toolchains[FLUTTER_TOOLCHAIN] != None)]

_flutter_probe = rule(
    implementation = _flutter_probe_impl,
    doc = "Reports whether the optional flutter toolchain resolves, as it does for pub_deploy.",
    toolchains = [config_common.toolchain_type(FLUTTER_TOOLCHAIN, mandatory = False)],
)

def _config_content_test_impl(ctx):
    env = analysistest.begin(ctx)
    content = sole_file_write(env)
    config = json.decode(content)["config"]
    asserts.equals(env, "fail", config["api_compat"], "config must default api_compat to fail")
    asserts.equals(env, "registry", config["api_baseline"], "config must default api_baseline to registry")
    apitool = config["apitool_rloc"]
    asserts.true(
        env,
        apitool.startswith("_main/dart/private/tools/dart_apitool/") and apitool.endswith(".dill"),
        "config must carry the dart_apitool kernel: " + apitool,
    )
    flutter = ctx.attr.flutter_probe[_FlutterProbeInfo].present
    paths = [str(value) for value in config.values()]
    asserts.equals(env, flutter, "flutter_dart_rloc" in config, "config carries the pinned flutter dart iff a flutter toolchain resolves: " + content)
    asserts.equals(env, flutter, any([path.endswith("flutter_dart_apitool.dill") for path in paths]), "config carries the dart_apitool kernel of the flutter dart iff a flutter toolchain resolves: " + content)
    asserts.equals(env, flutter, any([path.endswith("flutter.version.json") for path in paths]), "config carries the flutter root iff a flutter toolchain resolves: " + content)
    return analysistest.end(env)

_config_content_test = analysistest.make(
    _config_content_test_impl,
    attrs = {"flutter_probe": attr.label(mandatory = True, providers = [_FlutterProbeInfo])},
)

def pub_config_content_tests(name):
    """Checks that the pub config defaults api_compat to fail against the registry."""
    _flutter_probe(name = name + "_flutter_probe")
    _config_content_test(
        name = name,
        size = "small",
        flutter_probe = ":" + name + "_flutter_probe",
        target_under_test = ":pub_demo_config",
    )
