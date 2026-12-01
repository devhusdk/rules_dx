"""Canonical version pins stay equal to MODULE.bazel literals."""

load("//core/private:pins_data.bzl", _ARCHIVES = "ARCHIVES", _DATA = "DATA", _PINS = "PINS")
load("@rules_julia//julia/private:versions.bzl", _RULES_JULIA_DEFAULT_VERSION = "JULIA_DEFAULT_VERSION")
load("@rules_py//py/private/interpreter:versions.bzl", _RULES_PY_RELEASE_BASE_URL = "DEFAULT_RELEASE_BASE_URL", _RULES_PY_RELEASE_DATES = "DEFAULT_RELEASE_DATES")
load("@rules_zig//zig/private:versions.bzl", _RULES_ZIG_TOOL_VERSIONS = "TOOL_VERSIONS")
load("//core/private/testing:defs.bzl", "expect_equal", "expect_false", "starlark_test")
load(":cuda.bzl", _CUDA_CELLS = "CUDA_CELLS", _CUDA_MAX_HOST_CLANG_MAJOR = "CUDA_MAX_HOST_CLANG_MAJOR", _CUDA_REDIST_SHA256 = "CUDA_REDIST_SHA256", _CUDA_REDIST_URL = "CUDA_REDIST_URL", _CUDA_REDIST_VERSION = "CUDA_REDIST_VERSION", _MOD_CUDA_VERSION = "CUDA_VERSION", _MOD_RULES_CUDA_VERSION = "RULES_CUDA_VERSION")
load(":python.bzl", _MOD_PYTHON_VERSION = "PYTHON_VERSION")
load(":toolchain_indexes.bzl", _GO_SDK_INDEX = "GO_SDK_INDEX", _PBS_INDEX = "PBS_INDEX")
load(":rust.bzl", _CRATE_BAZEL_LOCK = "CRATE_BAZEL_LOCK", _CRATE_CARGO_LOCK = "CRATE_CARGO_LOCK", _MOD_RUST_VERSION = "RUST_VERSION")
load(":versions.bzl", _APPLE_SUPPORT_VERSION = "TESTED_APPLE_SUPPORT", _ASPECT_RULES_JEST_VERSION = "ASPECT_RULES_JEST_VERSION", _ASPECT_RULES_JS_VERSION = "ASPECT_RULES_JS_VERSION", _ASPECT_RULES_TS_VERSION = "ASPECT_RULES_TS_VERSION", _AVRO_CPP_VERSION = "AVRO_CPP_VERSION", _BAZEL_LIB_VERSION = "BAZEL_LIB_VERSION", _BAZEL_SKYLIB_VERSION = "BAZEL_SKYLIB_VERSION", _BAZEL_WORKER_API_VERSION = "TESTED_BAZEL_WORKER_API", _CUDA_VERSION = "CUDA_VERSION", _DART_SDK_VERSION = "DART_SDK_VERSION", _DOTNET_VERSION = "DOTNET_VERSION", _FLUTTER_SDK_VERSION = "FLUTTER_SDK_VERSION", _FMT_VERSION = "FMT_VERSION", _GAZELLE_VERSION = "GAZELLE_VERSION", _GOOGLETEST_VERSION = "GOOGLETEST_VERSION", _GO_LANGUAGE_FLOOR = "GO_LANGUAGE_FLOOR", _GO_SDK_SDKS = "GO_SDK_SDKS", _GO_SDK_VERSION = "GO_SDK_VERSION", _JAVA_RUNTIME_VERSION = "JAVA_RUNTIME_VERSION", _JULIA_VERSION = "JULIA_VERSION", _JVM_TOOL_VERSIONS = "JVM_TOOL_VERSIONS", _LLVM_VERSION = "LLVM_VERSION", _LUA_VERSION = "LUA_VERSION", _NPM_DEV_HUBS = "NPM_DEV_HUBS", _NPM_HUBS = "NPM_HUBS", _NPM_LOCKS = "NPM_LOCKS", _PLATFORMS_VERSION = "PLATFORMS_VERSION", _PNPM_VERSION = "PNPM_VERSION", _PROTOBUF_VERSION = "TESTED_PROTOBUF", _PYTHON_VERSION = "PYTHON_VERSION", _RUBY_VERSION = "RUBY_VERSION", _RULES_ANDROID_VERSION = "RULES_ANDROID_VERSION", _RULES_APPLE_VERSION = "TESTED_RULES_APPLE", _RULES_CC_VERSION = "RULES_CC_VERSION", _RULES_CUDA_VERSION = "RULES_CUDA_VERSION", _RULES_DART_VERSION = "RULES_DART_VERSION", _RULES_DOTNET_VERSION = "RULES_DOTNET_VERSION", _RULES_FLUTTER_VERSION = "RULES_FLUTTER_VERSION", _RULES_GO_VERSION = "TESTED_RULES_GO", _RULES_JAVA_VERSION = "RULES_JAVA_VERSION", _RULES_JULIA_VERSION = "RULES_JULIA_VERSION", _RULES_JVM_EXTERNAL_VERSION = "TESTED_RULES_JVM_EXTERNAL", _RULES_KOTLIN_VERSION = "TESTED_RULES_KOTLIN", _RULES_NODEJS_VERSION = "RULES_NODEJS_VERSION", _RULES_PERL_VERSION = "RULES_PERL_VERSION", _RULES_PROTO_VERSION = "RULES_PROTO_VERSION", _RULES_PYTHON_VERSION = "RULES_PYTHON_VERSION", _RULES_PY_VERSION = "RULES_PY_VERSION", _RULES_RUST_VERSION = "RULES_RUST_VERSION", _RULES_RUST_WASM_BINDGEN_VERSION = "RULES_RUST_WASM_BINDGEN_VERSION", _RULES_SCALA_VERSION = "TESTED_RULES_SCALA", _RULES_SHELL_VERSION = "RULES_SHELL_VERSION", _RULES_SWIFT_VERSION = "RULES_SWIFT_VERSION", _RULES_ZIG_VERSION = "RULES_ZIG_VERSION", _RUSTFMT_VERSION = "RUSTFMT_VERSION", _RUST_EDITION = "RUST_EDITION", _RUST_VERSION = "RUST_VERSION", _SCALA_VERSION = "SCALA_VERSION", _SWIFT_VERSION = "SWIFT_VERSION", _TYPEDOC_VERSION = "TYPEDOC_VERSION", _TYPESCRIPT_API_VERSION = "TYPESCRIPT_API_VERSION", _TYPESCRIPT_INTEGRITY = "TYPESCRIPT_INTEGRITY", _TYPESCRIPT_VERSION = "TYPESCRIPT_VERSION", _VUE_COMPONENT_META_VERSION = "VUE_COMPONENT_META_VERSION", _ZIG_VERSION = "ZIG_VERSION")

visibility("private")

def versions_contract_tests(name):
    """Fails when a tracked copy drifts from its canonical pin."""
    go_archive_pins = []
    for platform in _GO_SDK_SDKS:
        for pin in _GO_SDK_SDKS[platform]:
            go_archive_pins.append(pin)
    go_index_mismatches = [
        "{} {}".format(version, platform)
        for version, sdks in _GO_SDK_INDEX.items()
        for platform, (archive, sha) in sdks.items()
        if not archive.startswith("go" + version + ".") or len(sha) != 64
    ]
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
            "rustfmt_version = \"" + _RUSTFMT_VERSION + "\"",
            "edition = \"" + _RUST_EDITION + "\"",
            "cargo_lockfile = \"" + _CRATE_CARGO_LOCK + "\"",
            "lockfile = \"" + _CRATE_BAZEL_LOCK + "\"",
        ],
    )
    npm_pins = "\n".join(
        ["use_repo(npm, " + ", ".join(["\"" + hub + "\"" for hub in _NPM_HUBS]) + ")"] +
        ["pnpm_lock = \"" + lock + "\"," for lock in _NPM_LOCKS],
    )
    npm_dev_block = "use_repo(\n    npm_dev,\n" + "".join(["    \"" + hub + "\",\n" for hub in _NPM_DEV_HUBS])
    starlark_test(
        name = name,
        mode = "execution",
        checks = [
            expect_equal("go sdk index entries name their version", go_index_mismatches, []),
            expect_equal("pbs index entries name their release", pbs_index_mismatches, []),
            expect_equal("pbs index covers the rules_py default releases", sorted(_PBS_INDEX.keys()), sorted(pbs_default_releases)),
            expect_equal("python module follows canonical", _MOD_PYTHON_VERSION, _PYTHON_VERSION),
            expect_equal("dotnet archive url follows canonical", _ARCHIVES["rules_dotnet"]["urls"][0], "https://github.com/bazel-contrib/rules_dotnet/releases/download/v" + _RULES_DOTNET_VERSION + "/rules_dotnet-v" + _RULES_DOTNET_VERSION + ".tar.gz"),
            expect_equal("dotnet archive strip prefix follows canonical", _ARCHIVES["rules_dotnet"]["strip_prefix"], "rules_dotnet-" + _RULES_DOTNET_VERSION),
            expect_equal("dotnet pins.json follows canonical", _ARCHIVES["rules_dotnet"]["version"], _RULES_DOTNET_VERSION),
            expect_equal("perl archive url follows canonical", _ARCHIVES["rules_perl"]["urls"][0], "https://github.com/bazel-contrib/rules_perl/releases/download/" + _RULES_PERL_VERSION + "/rules_perl-" + _RULES_PERL_VERSION + ".tar.gz"),
            expect_equal("perl pins.json follows canonical", _ARCHIVES["rules_perl"]["version"], _RULES_PERL_VERSION),
            expect_equal("zig archive url follows canonical", _ARCHIVES["rules_zig"]["urls"][0], "https://github.com/hermeticbuild/rules_zig/releases/download/v" + _RULES_ZIG_VERSION + "/rules_zig-" + _RULES_ZIG_VERSION + ".tar.gz"),
            expect_equal("zig archive strip prefix follows canonical", _ARCHIVES["rules_zig"]["strip_prefix"], "rules_zig-" + _RULES_ZIG_VERSION),
            expect_equal("zig pins.json follows canonical", _ARCHIVES["rules_zig"]["version"], _RULES_ZIG_VERSION),
            expect_equal("rules_julia default toolchain follows canonical", _RULES_JULIA_DEFAULT_VERSION, _JULIA_VERSION),
            expect_false("rules_zig lacks the pinned Zig while //zig/private:sdk_versions.json supplies it; once it lists it, delete that file and its zig.index line and flip this to expect_true (#13964)", _ZIG_VERSION in _RULES_ZIG_TOOL_VERSIONS),
            expect_equal("cuda pins.json follows canonical", _DATA["dx_cuda"]["version"], _CUDA_REDIST_VERSION),
            expect_equal("rust module follows canonical", _MOD_RUST_VERSION, _RUST_VERSION),
            expect_equal("cuda module follows canonical", _MOD_CUDA_VERSION, _CUDA_VERSION),
            expect_equal("cuda rules module follows canonical", _MOD_RULES_CUDA_VERSION, _RULES_CUDA_VERSION),
            expect_equal("cuda rules pins.json follows canonical", _ARCHIVES["rules_cuda"]["version"], _RULES_CUDA_VERSION),
            expect_equal("cuda max host clang major is a number", type(_CUDA_MAX_HOST_CLANG_MAJOR), "int"),
            expect_equal("cuda redist version extends the toolkit version", _CUDA_REDIST_VERSION.startswith(_CUDA_VERSION + "."), True),
            expect_equal("cuda pin urls sit under their cell platform", cuda_pin_urls_match_platform, [True] * len(cuda_pin_urls_match_platform)),
            expect_equal("cuda redist sha is sha256", len(_CUDA_REDIST_SHA256), 64),
            expect_equal("cuda redist url names the redist version", _CUDA_REDIST_URL.endswith("redistrib_" + _CUDA_REDIST_VERSION + ".json"), True),
            expect_equal("swift linux pins.json follows canonical", _PINS["dx_swift_format"]["swift_linux"]["version"], _SWIFT_VERSION),
            expect_equal("swift windows pins.json follows canonical", _PINS["dx_swift_format"]["swift_windows"]["version"], _SWIFT_VERSION),
            expect_equal("ruby pins.json follows canonical", _DATA["dx_ruby"]["portable_ruby"]["version"], _RUBY_VERSION),
        ],
        file_blocks = {
            "//:MODULE.bazel": [
                npm_dev_block,
                "dx_pins.archive(\n    name = \"cuda_redistrib_json\",\n    key = \"redist_manifest\",\n    pins = \"//cuda:pins.json\",\n)",
            ],
            "//tools/bazelrc:src/lib.rs": [
                "\"build --java_runtime_version=" + _JAVA_RUNTIME_VERSION + "\",",
                "\"build --tool_java_runtime_version=" + _JAVA_RUNTIME_VERSION + "\",",
            ],
        },
        file_checks = {
            "//:.bazelrc": "common --check_direct_dependencies=error",
            "//:package.json": "\"packageManager\": \"pnpm@" + _PNPM_VERSION + "\"\n" +
                               "    \"typescript\": \"" + _TYPESCRIPT_API_VERSION + "\",",
            "//javascript/private/quality:package.json": "\"typedoc\": \"" + _TYPEDOC_VERSION + "\",\n    \"typescript\": \"" + _TYPESCRIPT_API_VERSION + "\",",
            "//javascript/private/quality:pnpm-lock.yaml": "  vue-component-meta@" + _VUE_COMPONENT_META_VERSION + ":\n",
            "//:rustfmt.toml": "edition = \"" + _RUST_EDITION + "\"",
            "//third_party/dotnet:paket.lock": "Google.Protobuf (3." + _PROTOBUF_VERSION + ")",
            "//third_party/go:go.mod": "go " + _GO_LANGUAGE_FLOOR,
            "//third_party/jvm:scalafix/libs.versions.toml": "module = \"ch.epfl.scala:scalafix-cli_2.13." + _SCALA_VERSION.split(".")[2] + "\", version = \"" + _JVM_TOOL_VERSIONS["scalafix"] + "\"",
            "//scala:pins.json": "/download/v" + _RULES_SCALA_VERSION + "/rules_scala-v" + _RULES_SCALA_VERSION + ".tar.gz",
            "//scala/private/toolchain:config_extension.bzl": "SCALA_VERSION = \"" + _SCALA_VERSION + "\"",
            "//julia:pins.json": "/rules_julia/archive/" + _RULES_JULIA_VERSION + ".tar.gz",
            "//zig:lang.json": "\"@zig_" + _ZIG_VERSION + "_{zig}//:zig_toolchain\"",
            "//:MODULE.bazel": "name = \"rules_rust\", version = \"" + _RULES_RUST_VERSION + "\"\n" +
                               "name = \"rules_rust_wasm_bindgen\", version = \"" + _RULES_RUST_WASM_BINDGEN_VERSION + "\"\n" +
                               "name = \"protobuf\", version = \"" + _PROTOBUF_VERSION + "\"\n" +
                               "name = \"rules_android\", version = \"" + _RULES_ANDROID_VERSION + "\"\n" +
                               "name = \"rules_cc\", version = \"" + _RULES_CC_VERSION + "\"\n" +
                               "name = \"llvm\", version = \"" + _LLVM_VERSION + "\"\n" +
                               "name = \"googletest\", version = \"" + _GOOGLETEST_VERSION + "\"\n" +
                               "name = \"rules_python\", version = \"" + _RULES_PYTHON_VERSION + "\"\n" +
                               "name = \"rules_go\", version = \"" + _RULES_GO_VERSION + "\"\n" +
                               "name = \"gazelle\", version = \"" + _GAZELLE_VERSION + "\"\n" +
                               "name = \"rules_shell\", version = \"" + _RULES_SHELL_VERSION + "\"\n" +
                               "name = \"apple_support\", version = \"" + _APPLE_SUPPORT_VERSION + "\"\n" +
                               "name = \"rules_apple\", version = \"" + _RULES_APPLE_VERSION + "\"\n" +
                               "name = \"platforms\", version = \"" + _PLATFORMS_VERSION + "\"\n" +
                               "name = \"bazel_skylib\", version = \"" + _BAZEL_SKYLIB_VERSION + "\"\n" +
                               "name = \"rules_proto\", version = \"" + _RULES_PROTO_VERSION + "\"\n" +
                               "name = \"rules_java\", version = \"" + _RULES_JAVA_VERSION + "\"\n" +
                               "name = \"rules_kotlin\", version = \"" + _RULES_KOTLIN_VERSION + "\"\n" +
                               "name = \"bazel_worker_api\", version = \"" + _BAZEL_WORKER_API_VERSION + "\"\n" +
                               "name = \"bazel_lib\", version = \"" + _BAZEL_LIB_VERSION + "\"\n" +
                               "name = \"rules_jvm_external\", version = \"" + _RULES_JVM_EXTERNAL_VERSION + "\"\n" +
                               "name = \"rules_swift\", version = \"" + _RULES_SWIFT_VERSION + "\"\n" +
                               "name = \"rules_dart\", version = \"" + _RULES_DART_VERSION + "\"\n" +
                               "name = \"rules_flutter\", version = \"" + _RULES_FLUTTER_VERSION + "\"\n" +
                               "dart.toolchain(dart_version = \"" + _DART_SDK_VERSION + "\")\n" +
                               "flutter.toolchain(flutter_version = \"" + _FLUTTER_SDK_VERSION + "\")\n" +
                               "zig_sdk.toolchain(zig_version = \"" + _ZIG_VERSION + "\")\n" +
                               "name = \"lua\", version = \"" + _LUA_VERSION + "\"\n" +
                               "name = \"avro-cpp\", version = \"" + _AVRO_CPP_VERSION + "\"\n" +
                               "bazel_dep(name = \"fmt\", version = \"" + _FMT_VERSION + "\", dev_dependency = True)\n" +
                               "name = \"rules_py\", version = \"" + _RULES_PY_VERSION + "\"\n" +
                               "name = \"aspect_rules_js\", version = \"" + _ASPECT_RULES_JS_VERSION + "\"\n" +
                               "name = \"aspect_rules_ts\", version = \"" + _ASPECT_RULES_TS_VERSION + "\"\n" +
                               "name = \"aspect_rules_jest\", version = \"" + _ASPECT_RULES_JEST_VERSION + "\"\n" +
                               "name = \"rules_nodejs\", version = \"" + _RULES_NODEJS_VERSION + "\"\n" +
                               "dotnet_version = \"" + _DOTNET_VERSION + "\"\n" +
                               "version = \"" + _GO_SDK_VERSION + "\"\n" +
                               "go" + _GO_SDK_VERSION + ".linux-amd64.tar.gz\n" +
                               "version = \"" + _TYPESCRIPT_VERSION + "\"\n" +
                               _TYPESCRIPT_INTEGRITY + "\n" +
                               "python_version = \"" + _PYTHON_VERSION + "\"\n" +
                               "versions = [\"" + _RUST_VERSION + "\"]\n" +
                               npm_pins + "\n" +
                               mirror_pins,
        },
    )
