"""Toolchain and ruleset versions."""

visibility("public")

RULES_RUST_VERSION = "0.76.0"
RULES_RS_VERSION = "0.2.7"
RUST_VERSION = "1.99.1"
RUSTFMT_VERSION = "1.99.1"
RUST_EDITION = "2024"

RULES_CC_VERSION = "0.2.30"
LLVM_VERSION = "0.8.28"
RULES_CUDA_VERSION = "240c4bedab5bdbfe1e9115e337c3a59fb1341634"
CUDA_VERSION = "13.4"
CUDA_REDIST_VERSION = "13.4.2"

TESTED_APPLE_SUPPORT = "2.14.0"
GO_SDK_VERSION = "1.27.4"

GO_SDK_SDKS = {
    "darwin_amd64": ["go1.27.4.darwin-amd64.tar.gz", "2b799377704ef12db39bd254995d5c348c9cc8d86562ca817724390e56c38f43"],
    "darwin_arm64": ["go1.27.4.darwin-arm64.tar.gz", "91a44a2b8a716600ad94a4f143e156116620db8828086a6e3602291be9bd0bb4"],
    "linux_amd64": ["go1.27.4.linux-amd64.tar.gz", "7226736c2339719cda28fbf3a54d71aa63bcefe376e98cef00034268dab24840"],
    "linux_arm64": ["go1.27.4.linux-arm64.tar.gz", "3392582988a273a87ab5043ee1b2c9c17a2c3c00580bf9326c47a2e0aaaeac92"],
    "windows_amd64": ["go1.27.4.windows-amd64.zip", "178ab98950ac69ab25069307dc6ade79f3816e414cce95b4da166a115cde1e7e"],
    "windows_arm64": ["go1.27.4.windows-arm64.zip", "9e7a72565792b8ab370b37ac9ac109799237abacb39ff2f541c438b963c0cc64"],
}

RULES_PY_VERSION = "2.0.0-rc1"
PYTHON_VERSION = "3.12"

ASPECT_RULES_JS_VERSION = "3.6.1"
ASPECT_RULES_TS_VERSION = "3.10.1"
TYPESCRIPT_VERSION = "6.0.3"

VUE_COMPONENT_META_VERSION = "3.4.1"
SVELTE2TSX_VERSION = "0.7.63"
SVELTE_VERSION = "5.57.0"
ASTRO_COMPILER_VERSION = "4.0.0"
MDX_VERSION = "3.1.1"
TYPESCRIPT_INTEGRITY = "sha512-y2TvuxSZPDyQakkFRPZHKFm+KKVqIisdg9/CZwm9ftvKXLP8NRWj38/ODjNbr43SsoXqNuAisEf1GdCxqWcdBw=="
NODE_VERSION_PREFIX = "v22."

SCALA_VERSION = "2.13.18"

DOTNET_VERSION = "10.0.403"

RUBY_VERSION = "3.4.12"

SWIFT_VERSION = "6.4.2"

RULES_DART_VERSION = "0.12.1"
JULIA_VERSION = "1.13.4"

JULIA_RUNTIME_VERSION = JULIA_VERSION
AVRO_CPP_VERSION = "1.12.0.bcr.1"
FMT_VERSION = "12.2.0.bcr.1"

JAVA_MAJOR = "25"

JVM_CHECK_HEAP_FLAGS = [
    "-Xmx512m",
    "-Xss64m",
    "-XX:+UseSerialGC",
    "-XX:MinHeapFreeRatio=10",
    "-XX:MaxHeapFreeRatio=30",
]

GOOGLE_JAVA_FORMAT_JVM_FLAGS = [
    "--add-exports=jdk.compiler/com.sun.tools.javac.%s=ALL-UNNAMED" % package
    for package in ["api", "code", "file", "parser", "tree", "util"]
]

UNSAFE_MEMORY_JVM_FLAGS = ["--sun-misc-unsafe-memory-access=allow"]

JVM_HOST_FLAGS = JVM_CHECK_HEAP_FLAGS + GOOGLE_JAVA_FORMAT_JVM_FLAGS + UNSAFE_MEMORY_JVM_FLAGS + [
    "-XX:+ExitOnOutOfMemoryError",
    "-XX:+DisplayVMOutputToStderr",
]

ERROR_PRONE_JVM_FLAGS = [
    "--add-exports=jdk.compiler/com.sun.tools.javac.%s=ALL-UNNAMED" % package
    for package in ["api", "code", "comp", "file", "main", "model", "parser", "processing", "tree", "util"]
] + [
    "--add-opens=jdk.compiler/com.sun.tools.javac.%s=ALL-UNNAMED" % package
    for package in ["code", "comp"]
]
