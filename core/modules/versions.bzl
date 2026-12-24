"""Toolchain and ruleset versions."""

visibility("public")

RULES_RUST_VERSION = "0.76.0"
RULES_RS_VERSION = "0.2.7"
RUST_VERSION = "1.99.1"
RUSTFMT_VERSION = "1.99.1"
RUST_EDITION = "2024"

RULES_CC_VERSION = "0.2.31"
LLVM_VERSION = "0.8.28"
RULES_CUDA_VERSION = "0488dd782551ef94a17debfe9531a0a3900292bc"
CUDA_VERSION = "13.4"
CUDA_REDIST_VERSION = "13.4.2"

TESTED_APPLE_SUPPORT = "2.14.0"
GO_SDK_VERSION = "1.27.5"

GO_SDK_SDKS = {
    "darwin_amd64": ["go1.27.5.darwin-amd64.tar.gz", "830cfc7aa9cac957f03908131bee2a0e0e5d5b22f1596e2b5dcdd8740e1ee597"],
    "darwin_arm64": ["go1.27.5.darwin-arm64.tar.gz", "fc3e42ad253316ca380b8c79650e5949a2070035240bcba14020400eef19d2b0"],
    "linux_amd64": ["go1.27.5.linux-amd64.tar.gz", "174b28eaedab04ef98bf14ee72d24122d14f66fcde618c76028b61d9f88fff91"],
    "linux_arm64": ["go1.27.5.linux-arm64.tar.gz", "6646f0fca41f88090aef3ebbfc2b93a80b33c329f16f8a140302809eea0ebbdb"],
    "windows_amd64": ["go1.27.5.windows-amd64.zip", "d32fac0b088b92c35df5c230fd5e8a71f3b68c5196c5c53dd349cbcb989e1847"],
    "windows_arm64": ["go1.27.5.windows-arm64.zip", "b7e41817ec8dac63a69df507c489b0ea4d958e7fd14fd16e2cf3656b14abf2ef"],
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
JULIA_VERSION = "1.13.5"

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

SHORT_RUN_JVM_FLAGS = [
    "-XX:+UseSerialGC",
    "-XX:TieredStopAtLevel=1",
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
