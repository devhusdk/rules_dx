"""Toolchain and ruleset versions."""

visibility("public")

RULES_RUST_VERSION = "0.76.0"
RULES_RS_VERSION = "0.2.7"
RUST_VERSION = "1.99.1"
RUSTFMT_VERSION = "1.99.1"
RUST_EDITION = "2024"

RULES_CC_VERSION = "0.2.31"
LLVM_VERSION = "0.8.28"

TESTED_APPLE_SUPPORT = "2.14.0"
GO_SDK_VERSION = "1.27.5"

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
NODE_VERSION_PREFIX = "v22."

SCALA_VERSION = "2.13.18"

DOTNET_VERSION = "10.0.403"
DOTNET_FRAMEWORK = "net" + ".".join(DOTNET_VERSION.split(".")[:2])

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
