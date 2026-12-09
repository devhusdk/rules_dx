"""Toolchain and ruleset versions."""

load(":lock_registry.bzl", "LOCK_REGISTRY")

visibility("public")

RULES_RUST_VERSION = "0.75.0"
RULES_RUST_PROST_VERSION = "0.75.0"
RULES_RUST_WASM_BINDGEN_VERSION = "0.75.0"
RUST_VERSION = "1.99.1"
RUSTFMT_VERSION = "1.99.1"
RUST_EDITION = "2024"

RULES_CC_VERSION = "0.2.29"
GOOGLETEST_VERSION = "1.18.0.bcr.1"
LLVM_VERSION = "0.8.27"
RULES_CUDA_VERSION = "ec5321a606f8401e102ab7ccab278688d6b7218e"
CUDA_VERSION = "13.4"
CUDA_REDIST_VERSION = "13.4.2"

TESTED_RULES_GO = "0.65.0"
GAZELLE_VERSION = "0.54.0"
RULES_SHELL_VERSION = "0.10.0"
TESTED_APPLE_SUPPORT = "2.13.0"
TESTED_RULES_APPLE = "5.4.0"
PLATFORMS_VERSION = "1.1.0"
BAZEL_SKYLIB_VERSION = "1.9.2"
RULES_PROTO_VERSION = "7.1.0"
TESTED_PROTOBUF = "37.0-rc3"
GO_SDK_VERSION = "1.27.4"
GO_LANGUAGE_FLOOR = "1.26.0"

GO_SDK_SDKS = {
    "darwin_amd64": ["go1.27.4.darwin-amd64.tar.gz", "2b799377704ef12db39bd254995d5c348c9cc8d86562ca817724390e56c38f43"],
    "darwin_arm64": ["go1.27.4.darwin-arm64.tar.gz", "91a44a2b8a716600ad94a4f143e156116620db8828086a6e3602291be9bd0bb4"],
    "linux_amd64": ["go1.27.4.linux-amd64.tar.gz", "7226736c2339719cda28fbf3a54d71aa63bcefe376e98cef00034268dab24840"],
    "linux_arm64": ["go1.27.4.linux-arm64.tar.gz", "3392582988a273a87ab5043ee1b2c9c17a2c3c00580bf9326c47a2e0aaaeac92"],
    "windows_amd64": ["go1.27.4.windows-amd64.zip", "178ab98950ac69ab25069307dc6ade79f3816e414cce95b4da166a115cde1e7e"],
    "windows_arm64": ["go1.27.4.windows-arm64.zip", "9e7a72565792b8ab370b37ac9ac109799237abacb39ff2f541c438b963c0cc64"],
}

RULES_PYTHON_VERSION = "2.5.1"
RULES_PY_VERSION = "2.0.0-alpha.11"
PYTHON_VERSION = "3.12"

ASPECT_RULES_JS_VERSION = "3.6.1"
ASPECT_RULES_TS_VERSION = "3.10.1"
ASPECT_RULES_JEST_VERSION = "0.26.0"
RULES_NODEJS_VERSION = "6.7.7"
TYPESCRIPT_VERSION = "6.0.3"

TYPESCRIPT_API_VERSION = "6.0.3"
TYPEDOC_VERSION = "0.28.20"
VUE_COMPONENT_META_VERSION = "3.3.14"
SVELTE2TSX_VERSION = "0.7.63"
SVELTE_VERSION = "5.57.0"
ASTRO_COMPILER_VERSION = "4.0.0"
MDX_VERSION = "3.1.1"
TYPESCRIPT_INTEGRITY = "sha512-y2TvuxSZPDyQakkFRPZHKFm+KKVqIisdg9/CZwm9ftvKXLP8NRWj38/ODjNbr43SsoXqNuAisEf1GdCxqWcdBw=="
PNPM_VERSION = "10.34.5"
NODE_VERSION_PREFIX = "v22."

RULES_JAVA_VERSION = "10.0.0"
RULES_ANDROID_VERSION = "0.8.1"
TESTED_RULES_KOTLIN = "2.4.21"
TESTED_RULES_SCALA = "7.4.1"
TESTED_BAZEL_WORKER_API = "0.0.11"
SCALA_VERSION = "2.13.18"
TESTED_RULES_JVM_EXTERNAL = "7.2"

RULES_DOTNET_VERSION = "0.23.0"
BAZEL_LIB_VERSION = "3.9.0"
DOTNET_VERSION = "10.0.403"

RUBY_VERSION = "3.4.12"

RULES_ZIG_VERSION = "0.17.0"
ZIG_VERSION = "0.17.1"

RULES_SWIFT_VERSION = "4.3.0"
SWIFT_VERSION = "6.4.2"

RULES_JULIA_VERSION = "0.9.0"
RULES_DART_VERSION = "0.12.0"
RULES_FLUTTER_VERSION = "0.4.0"
DART_SDK_VERSION = "3.14.1"
FLUTTER_SDK_VERSION = "3.50.0"
JULIA_VERSION = "1.13.4"

JULIA_RUNTIME_VERSION = JULIA_VERSION
RULES_PERL_VERSION = "2.1.0"
LUA_VERSION = "5.5.0"
AVRO_CPP_VERSION = "1.12.0.bcr.1"
FMT_VERSION = "12.2.0.bcr.1"

CONSUMER_BAZEL_DEPS = {
    "rules_rust": struct(floor = RULES_RUST_VERSION, tested = RULES_RUST_VERSION),
    "rules_rust_wasm_bindgen": struct(floor = RULES_RUST_WASM_BINDGEN_VERSION, tested = RULES_RUST_WASM_BINDGEN_VERSION),
    "rules_rs": struct(floor = "0.2.6", tested = "0.2.6"),
    "rules_cc": struct(floor = RULES_CC_VERSION, tested = RULES_CC_VERSION),
    "rules_cc_autoconf": struct(floor = "0.39.0", tested = "0.39.0"),
    "llvm": struct(floor = LLVM_VERSION, tested = LLVM_VERSION),
    "rules_python": struct(floor = RULES_PYTHON_VERSION, tested = RULES_PYTHON_VERSION),
    "rules_go": struct(floor = TESTED_RULES_GO, tested = TESTED_RULES_GO),
    "gazelle": struct(floor = GAZELLE_VERSION, tested = GAZELLE_VERSION),
    "rules_shell": struct(floor = RULES_SHELL_VERSION, tested = RULES_SHELL_VERSION),
    "apple_support": struct(floor = TESTED_APPLE_SUPPORT, tested = TESTED_APPLE_SUPPORT),
    "rules_apple": struct(floor = TESTED_RULES_APPLE, tested = TESTED_RULES_APPLE),
    "platforms": struct(floor = PLATFORMS_VERSION, tested = PLATFORMS_VERSION),
    "bazel_skylib": struct(floor = BAZEL_SKYLIB_VERSION, tested = BAZEL_SKYLIB_VERSION),
    "rules_proto": struct(floor = RULES_PROTO_VERSION, tested = RULES_PROTO_VERSION),
    "protobuf": struct(floor = TESTED_PROTOBUF, tested = TESTED_PROTOBUF),
    "rules_java": struct(floor = RULES_JAVA_VERSION, tested = RULES_JAVA_VERSION),
    "rules_android": struct(floor = RULES_ANDROID_VERSION, tested = RULES_ANDROID_VERSION),
    "rules_kotlin": struct(floor = TESTED_RULES_KOTLIN, tested = TESTED_RULES_KOTLIN),
    "bazel_worker_api": struct(floor = TESTED_BAZEL_WORKER_API, tested = TESTED_BAZEL_WORKER_API),
    "bazel_lib": struct(floor = BAZEL_LIB_VERSION, tested = BAZEL_LIB_VERSION),
    "rules_jvm_external": struct(floor = TESTED_RULES_JVM_EXTERNAL, tested = TESTED_RULES_JVM_EXTERNAL),
    "rules_swift": struct(floor = RULES_SWIFT_VERSION, tested = RULES_SWIFT_VERSION),
    "bazel_linux_packages": struct(floor = "0.4.1", tested = "0.4.1"),
    "toml.bzl": struct(floor = "0.5.0", tested = "0.5.0"),
    "rules_dart": struct(floor = RULES_DART_VERSION, tested = RULES_DART_VERSION),
    "rules_flutter": struct(floor = RULES_FLUTTER_VERSION, tested = RULES_FLUTTER_VERSION),
    "rules_oci": struct(floor = "2.3.5", tested = "2.3.5"),
    "aspect_bazel_lib": struct(floor = "2.22.5", tested = "2.22.5"),
    "jq.bzl": struct(floor = "0.4.0", tested = "0.4.0"),
    "yq.bzl": struct(floor = "0.3.5", tested = "0.3.5"),
    "rules_pkg": struct(floor = "1.3.0", tested = "1.3.0"),
    "lua": struct(floor = LUA_VERSION, tested = LUA_VERSION),
    "rules_py": struct(floor = RULES_PY_VERSION, tested = RULES_PY_VERSION),
    "aspect_rules_js": struct(floor = ASPECT_RULES_JS_VERSION, tested = ASPECT_RULES_JS_VERSION),
    "aspect_rules_ts": struct(floor = ASPECT_RULES_TS_VERSION, tested = ASPECT_RULES_TS_VERSION),
    "aspect_rules_jest": struct(floor = ASPECT_RULES_JEST_VERSION, tested = ASPECT_RULES_JEST_VERSION),
    "rules_nodejs": struct(floor = RULES_NODEJS_VERSION, tested = RULES_NODEJS_VERSION),
    "hermetic_launcher": struct(floor = "0.0.17", tested = "0.0.17"),
    "windows_support": struct(floor = "0.5.0", tested = "0.5.0"),
    "google_benchmark": struct(floor = "1.10.0", tested = "1.10.0"),
    "libpfm": struct(floor = "4.11.0.bcr.2", tested = "4.11.0.bcr.2"),
    "rules_rust_prost": struct(floor = "0.75.0", tested = "0.75.0"),
    "with_cfg.bzl": struct(floor = "0.12.0", tested = "0.12.0"),
}

NPM_HUBS = ["dx_npm_tools"]
NPM_DEV_HUBS = ["dx_npm"]
NPM_LOCKS = [
    "//:" + LOCK_REGISTRY["npm"]["lock"],
    "//javascript/private/quality:" + LOCK_REGISTRY["npm"]["lock"],
]

JVM_TOOL_VERSIONS = {
    "scalafix": "0.14.9",
}

JAVA_MAJOR = "25"
JAVA_RUNTIME_VERSION = "remotejdk_" + JAVA_MAJOR

JVM_CHECK_HEAP_FLAGS = [
    "-Xmx512m",
    "-Xss64m",
    "-XX:+UseSerialGC",
    "-XX:MinHeapFreeRatio=10",
    "-XX:MaxHeapFreeRatio=30",
]

ERROR_PRONE_JVM_FLAGS = [
    "--add-exports=jdk.compiler/com.sun.tools.javac.%s=ALL-UNNAMED" % package
    for package in ["api", "code", "comp", "file", "main", "model", "parser", "processing", "tree", "util"]
] + [
    "--add-opens=jdk.compiler/com.sun.tools.javac.%s=ALL-UNNAMED" % package
    for package in ["code", "comp"]
]
