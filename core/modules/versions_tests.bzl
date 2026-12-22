"""Canonical version pins stay equal to MODULE.bazel literals."""

load("@rules_julia//julia/private:versions.bzl", _RULES_JULIA_DEFAULT_VERSION = "JULIA_DEFAULT_VERSION")
load("@rules_py//py/private/interpreter:versions.bzl", _RULES_PY_RELEASE_BASE_URL = "DEFAULT_RELEASE_BASE_URL", _RULES_PY_RELEASE_DATES = "DEFAULT_RELEASE_DATES")
load("//core:pins_data.bzl", _ARCHIVES = "ARCHIVES", _DATA = "DATA", _PINS = "PINS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":cuda.bzl", _CUDA_CELLS = "CUDA_CELLS")
load(":lock_registry.bzl", _LOCK_REGISTRY = "LOCK_REGISTRY")
load(":toolchain_indexes.bzl", _PBS_INDEX = "PBS_INDEX")
load(":versions.bzl", _APPLE_SUPPORT_VERSION = "TESTED_APPLE_SUPPORT", _ASPECT_RULES_JS_VERSION = "ASPECT_RULES_JS_VERSION", _ASPECT_RULES_TS_VERSION = "ASPECT_RULES_TS_VERSION", _AVRO_CPP_VERSION = "AVRO_CPP_VERSION", _CUDA_REDIST_VERSION = "CUDA_REDIST_VERSION", _CUDA_VERSION = "CUDA_VERSION", _DOTNET_VERSION = "DOTNET_VERSION", _FMT_VERSION = "FMT_VERSION", _GO_SDK_SDKS = "GO_SDK_SDKS", _GO_SDK_VERSION = "GO_SDK_VERSION", _JAVA_MAJOR = "JAVA_MAJOR", _JULIA_VERSION = "JULIA_VERSION", _LLVM_VERSION = "LLVM_VERSION", _PYTHON_VERSION = "PYTHON_VERSION", _RUBY_VERSION = "RUBY_VERSION", _RULES_CC_VERSION = "RULES_CC_VERSION", _RULES_CUDA_VERSION = "RULES_CUDA_VERSION", _RULES_DART_VERSION = "RULES_DART_VERSION", _RULES_PY_VERSION = "RULES_PY_VERSION", _RULES_RS_VERSION = "RULES_RS_VERSION", _RUST_EDITION = "RUST_EDITION", _RUST_VERSION = "RUST_VERSION", _SCALA_VERSION = "SCALA_VERSION", _SWIFT_VERSION = "SWIFT_VERSION", _TYPESCRIPT_INTEGRITY = "TYPESCRIPT_INTEGRITY", _TYPESCRIPT_VERSION = "TYPESCRIPT_VERSION", _VUE_COMPONENT_META_VERSION = "VUE_COMPONENT_META_VERSION")

visibility("private")

def versions_contract_tests(name):
    """Fails when a tracked copy drifts from its canonical pin."""
    go_archive_pins = []
    for platform in _GO_SDK_SDKS:
        for pin in _GO_SDK_SDKS[platform]:
            go_archive_pins.append(pin)
    pbs_index_mismatches = [
        "{} {}".format(release, key)
        for release, index in _PBS_INDEX.items()
        for key, (filename, sha) in index.items()
        if not filename.startswith("cpython-" + key.split("/")[0] + ".") or "+" + release.split("_")[3] + "-" not in filename or len(sha) != 64
    ]
    pbs_default_releases = [
        "release_index_v2_{}_{}_install_only".format(date, _RULES_PY_RELEASE_BASE_URL)
        for date in _RULES_PY_RELEASE_DATES
    ]
    cuda_pin_urls_match_platform = [
        ("/" + cell.rules_cuda_platform + "/") in pin.url
        for cell in _CUDA_CELLS.values()
        for pin in cell.components.values()
    ]
    mirror_pins = "\n".join(
        go_archive_pins + [
            "cargo_lock = \"//:" + _LOCK_REGISTRY["cargo"]["lock"] + "\"",
        ],
    )
    archive_checks = []
    for rule, url_prefix, tag in [
        ("rules_dotnet", "https://github.com/bazel-contrib/rules_dotnet/releases/download/v", "v"),
        ("rules_perl", "https://github.com/bazel-contrib/rules_perl/releases/download/", ""),
        ("rules_zig", "https://github.com/hermeticbuild/rules_zig/releases/download/v", ""),
    ]:
        archive = _ARCHIVES[rule]
        version = archive["version"]
        archive_checks.append(
            expect_equal(rule + " archive url follows its version", archive["urls"][0], url_prefix + version + "/" + rule + "-" + tag + version + ".tar.gz"),
        )
        if rule != "rules_perl" or "strip_prefix" in archive:
            archive_checks.append(expect_equal(rule + " archive strip prefix follows its version", archive["strip_prefix"], rule + "-" + version))
    starlark_test(
        name = name,
        mode = "execution",
        checks = archive_checks + [
            expect_equal("pbs index entries name their release", pbs_index_mismatches, []),
            expect_equal("pbs index covers the rules_py default releases", sorted(_PBS_INDEX.keys()), sorted(pbs_default_releases)),
            expect_equal("rules_julia default toolchain follows canonical", _RULES_JULIA_DEFAULT_VERSION, _JULIA_VERSION),
            expect_equal("cuda pins.json follows canonical", _DATA["dx_cuda"]["version"], _CUDA_REDIST_VERSION),
            expect_equal("cuda rules pins.json follows canonical", _ARCHIVES["rules_cuda"]["version"], _RULES_CUDA_VERSION),
            expect_equal("cuda redist version extends the toolkit version", _CUDA_REDIST_VERSION.startswith(_CUDA_VERSION + "."), True),
            expect_equal("cuda pin urls sit under their cell platform", cuda_pin_urls_match_platform, [True] * len(cuda_pin_urls_match_platform)),
            expect_equal("cuda redist url names the redist version", _DATA["dx_cuda"]["archives"]["redist_manifest"]["urls"][0].endswith("redistrib_" + _CUDA_REDIST_VERSION + ".json"), True),
            expect_equal("swift linux pins.json follows canonical", _PINS["dx_swift_format"]["swift_linux"]["version"], _SWIFT_VERSION),
            expect_equal("swift macos pins.json follows canonical", _PINS["dx_swift_format"]["swift_macos"]["version"], _SWIFT_VERSION),
            expect_equal("swift windows pins.json follows canonical", _PINS["dx_swift_format"]["swift_windows"]["version"], _SWIFT_VERSION),
            expect_equal("ruby pins.json follows canonical", _DATA["dx_ruby"]["portable_ruby"]["version"], _RUBY_VERSION),
        ],
        file_blocks = {
            "//:MODULE.bazel": [
                "    version = \"" + _RUST_VERSION + "\",\n)\nuse_repo(toolchains, \"dx_rust_toolchains\")",
                "dx_pins.archive(\n    name = \"cuda_redistrib_json\",\n    key = \"redist_manifest\",\n    pins = \"//cuda:pins.json\",\n)",
            ],
            "//tools/bazelrc:src/lib.rs": [
                "\"common --check_direct_dependencies=error\",",
                "\"build --java_runtime_version=remotejdk_" + _JAVA_MAJOR + "\",",
                "\"build --tool_java_runtime_version=remotejdk_" + _JAVA_MAJOR + "\",",
            ],
        },
        file_checks = {
            "//:package.json": "\"typescript\": \"" + _TYPESCRIPT_VERSION + "\",",
            "//javascript/private/quality:package.json": "\"typescript\": \"" + _TYPESCRIPT_VERSION + "\",",
            "//javascript/private/quality:pnpm-lock.yaml": "  vue-component-meta@" + _VUE_COMPONENT_META_VERSION + ":\n" +
                                                           "  typescript@" + _TYPESCRIPT_VERSION + ":\n    resolution: {integrity: " + _TYPESCRIPT_INTEGRITY + "}\n",
            "//:rustfmt.toml": "edition = \"" + _RUST_EDITION + "\"",
            "//java/private/deps:scalafix/libs.versions.toml": "module = \"ch.epfl.scala:scalafix-cli_2.13." + _SCALA_VERSION.split(".")[2] + "\", version = \"",
            "//scala/private/toolchain:config_extension.bzl": "SCALA_VERSION = \"" + _SCALA_VERSION + "\"",
            "//rust:lang.json": "\"@dx_rust_toolchains//rustc:default_{release}_" + _RUST_VERSION.replace(".", "_") + "_rust_toolchain\"",
            "//python:pins.json": "\"versions\": [\n    \"" + _PYTHON_VERSION + "\"",
            "//:MODULE.bazel": "name = \"rules_rs\", version = \"" + _RULES_RS_VERSION + "\"\n" +
                               "name = \"rules_cc\", version = \"" + _RULES_CC_VERSION + "\"\n" +
                               "name = \"llvm\", version = \"" + _LLVM_VERSION + "\"\n" +
                               "name = \"apple_support\", version = \"" + _APPLE_SUPPORT_VERSION + "\"\n" +
                               "name = \"rules_dart\", version = \"" + _RULES_DART_VERSION + "\"\n" +
                               "name = \"avro-cpp\", version = \"" + _AVRO_CPP_VERSION + "\"\n" +
                               "bazel_dep(name = \"fmt\", version = \"" + _FMT_VERSION + "\", dev_dependency = True)\n" +
                               "name = \"rules_py\", version = \"" + _RULES_PY_VERSION + "\"\n" +
                               "name = \"aspect_rules_js\", version = \"" + _ASPECT_RULES_JS_VERSION + "\"\n" +
                               "name = \"aspect_rules_ts\", version = \"" + _ASPECT_RULES_TS_VERSION + "\"\n" +
                               "dotnet_version = \"" + _DOTNET_VERSION + "\"\n" +
                               "version = \"" + _GO_SDK_VERSION + "\"\n" +
                               "go" + _GO_SDK_VERSION + ".linux-amd64.tar.gz\n" +
                               "python_version = \"" + _PYTHON_VERSION + "\"\n" +
                               mirror_pins,
        },
    )
