"""Real-result cases for Java, Kotlin and Scala tools."""

load("//scala/private/toolchain:releases.bzl", "SCALA_RELEASES", "version_suffix")
load(":real_result_case_kinds.bzl", "split_case", "typecheck_case")

visibility("private")

def _scala_dialect_case(name, source):
    """Returns the case that scalafmt reads a source with the right dialect in a target of the versions fixture."""
    return split_case("scalafmt", "format", "scala", name + "_clean", "//scala/tests/fixtures/versions:" + name, "scala/tests/fixtures/versions/" + source, "file is not formatted", config = "default")

def _scalafix_dialect_case(name, source):
    """Returns the case that scalafix reads a source with the right dialect in a target of the versions fixture."""
    case = split_case("scalafix", "lint", "scala", name + "_clean", "//scala/tests/fixtures/versions:" + name, "scala/tests/fixtures/versions/" + source, "Patch", config = "default")
    return case | {"absent": case["absent"] + ["error"]}

JVM_CASES = [
    {
        "name": "real_result_pmd_clean",
        "clean": [{"tool": "pmd", "path": "core/quality/testdata/jvmclean/Clean.java"}],
        "target": "//core/quality/testdata/jvmclean:java_clean",
        "config": "shared",
        "tool": "pmd",
        "capability": "lint",
        "class": "java",
        "contains": ["core/quality/testdata/jvmclean/Clean.java"],
        "absent": ["Fatal error"],
    },
    {
        "name": "real_result_detekt_clean",
        "clean": [{"tool": "detekt", "path": "core/quality/testdata/jvmclean/Clean.kt"}],
        "target": "//core/quality/testdata/jvmclean:kotlin_clean",
        "config": "shared",
        "tool": "detekt",
        "capability": "lint",
        "class": "kotlin",
        "contains": ["core/quality/testdata/jvmclean/Clean.kt"],
        "absent": ["Fatal error"],
    },
    {
        "name": "real_result_javac_unused_dep",
        "target": "//core/quality/testdata/jvm_owned:java_unused_dep",
        "config": "shared",
        "tool": "javac",
        "capability": "typecheck",
        "class": "java",
        "contains": ["unused_deps", "dropped_helper"],
        "absent": ["kept_helper", "Fatal error"],
        "linux_arm64": True,
        "macos_arm64": True,
    },
    {
        "name": "real_result_kotlinc_unused_dep",
        "target": "//core/quality/testdata/jvm_owned:kotlin_unused_dep",
        "config": "shared",
        "tool": "kotlinc",
        "capability": "typecheck",
        "class": "kotlin",
        "contains": ["unused_deps", "kt_dropped_helper"],
        "absent": ["kt_kept_helper", "Fatal error"],
        "linux_arm64": True,
        "macos_arm64": True,
    },
    {
        "name": "real_result_kotlinc_missing_dep",
        "target": "//core/quality/testdata/jvm_owned:kotlin_missing_dep",
        "config": "shared",
        "tool": "kotlinc",
        "capability": "typecheck",
        "class": "kotlin",
        "contains": ["missing_deps", "kt_kept_helper"],
        "absent": ["Fatal error"],
        "linux_arm64": True,
        "macos_arm64": True,
    },
    {
        "name": "real_result_kotlinc_associate_dep",
        "target": "//core/quality/testdata/jvm_owned:kotlin_associate_dep",
        "config": "shared",
        "tool": "kotlinc",
        "capability": "typecheck",
        "class": "kotlin",
        "contains": [],
        "absent": ["missing_deps", "unused_deps", "Fatal error"],
        "linux_arm64": True,
        "macos_arm64": True,
    },
    {
        "name": "real_result_scalac_unused_dep",
        "target": "//core/quality/testdata/jvm_owned:scala_unused_dep",
        "config": "shared",
        "tool": "scalac",
        "capability": "typecheck",
        "class": "scala",
        "contains": ["unused_deps", "sc_dropped_helper"],
        "absent": ["sc_kept_helper", "Fatal error"],
        "linux_arm64": True,
        "macos_arm64": True,
    },
    {
        "name": "real_result_scalac_missing_dep",
        "target": "//core/quality/testdata/jvm_owned:scala_missing_dep",
        "config": "shared",
        "tool": "scalac",
        "capability": "typecheck",
        "class": "scala",
        "contains": ["missing_deps", "sc_kept_helper"],
        "absent": ["Fatal error"],
        "linux_arm64": True,
        "macos_arm64": True,
    },
    {
        "name": "real_result_scalac_unnamed_dep",
        "target": "//scala/tests/fixtures/unnamed_deps:caller_2_13_18",
        "config": "shared",
        "tool": "scalac",
        "capability": "typecheck",
        "class": "scala",
        "contains": [],
        "absent": ["missing_deps", "Fatal error"],
        "linux_arm64": True,
        "macos_arm64": True,
    },
    {
        "name": "real_result_scalac_unused_silenced",
        "target": "//core/quality/testdata/jvm_owned:scala_unused_silenced",
        "config": "shared",
        "tool": "scalac",
        "capability": "typecheck",
        "class": "scala",
        "contains": ["ScalaUnusedSilenced.scala", "wartremover:AsInstanceOf"],
        "absent": ["Unused import", "Fatal error"],
        "linux_arm64": True,
        "macos_arm64": True,
    },
    typecheck_case("javac", "java", "ignored", "//core/quality/testdata/jvm_owned:java_ignored", ["JavaIgnored.java", "DefaultCharset"], ["StringCaseLocaleUsage", "Fatal error"]),
    typecheck_case("kotlinc", "kotlin", "ignored", "//core/quality/testdata/jvm_owned:kotlin_ignored", ["reportedValue"], ["hushed", "Fatal error"]),
    typecheck_case("scalac", "scala", "ignored", "//core/quality/testdata/jvm_owned:scala_ignored", ["reportedValue", "wartremover:AsInstanceOf"], ["hushed", "wartremover:Null", "Fatal error"]),
    split_case("google_java_format", "format", "java", "clean", "//java/tests/conformance:conformance", "java/tests/conformance/src/main/java/conformance/Greet.java", "file is not formatted", config = "default"),
    split_case("google_java_format", "format", "java", "unformatted", "//java/tests/conformance:format_dirty", "java/tests/conformance/FormatDirty.java", "file is not formatted", config = "default"),
    split_case("ktfmt", "format", "kotlin", "clean", "//kotlin/tests/conformance:conformance", "kotlin/tests/conformance/src/main/kotlin/conformance/Greet.kt", "file is not formatted", config = "default"),
    split_case("ktfmt", "format", "kotlin", "unformatted", "//kotlin/tests/conformance:format_dirty", "kotlin/tests/conformance/FormatDirty.kt", "file is not formatted", config = "default"),
    split_case("pmd", "lint", "java", "dirty", "//java/tests/conformance:lint_dirty", "java/tests/conformance/LintDirty.java", "CommentRequired"),
    split_case("spotbugs", "lint", "java", "android_clean", "//android/tests/fixtures/android_library:java_app", "android/tests/fixtures/android_library/app/com/example/dxapp/App.java", "analysis was incomplete", config = "workspace"),
    split_case("scalafix", "lint", "scala", "clean", "//core/quality/tests/testdata/scalafix_aux:core", "core/quality/tests/testdata/scalafix_aux/Core.scala", "Patch"),
    split_case("scalafix", "lint", "scala", "dirty", "//core/quality/tests/testdata/scalafix_aux:unused_lib", "core/quality/tests/testdata/scalafix_aux/Unused.scala", "Patch"),
    split_case("scalafmt", "format", "scala", "clean", "//scala/tests/conformance:conformance", "scala/tests/conformance/src/main/scala/conformance/Greet.scala", "file is not formatted", config = "default"),
    split_case("scalafmt", "format", "scala", "unformatted", "//scala/tests/conformance:format_dirty", "scala/tests/conformance/FormatDirty.scala", "file is not formatted", config = "default"),
    split_case("detekt", "lint", "kotlin", "dirty", "//kotlin/tests/conformance:lint_dirty", "kotlin/tests/conformance/LintDirty.kt", "ForbiddenMethodCall"),
] + [
    _scala_dialect_case("syntax" + version_suffix(version), "Scala%s.scala" % version.split(".")[0])
    for version in SCALA_RELEASES
] + [
    _scala_dialect_case(name, source)
    for name, source in {
        "braces": "Scala3.scala",
        "shared_2": "Shared.scala",
        "shared_3": "Shared.scala",
        "syntax_source3": "Source3.scala",
    }.items()
] + [
    _scalafix_dialect_case("syntax" + version_suffix(version), "Scala3.scala")
    for version in SCALA_RELEASES
    if version.startswith("3.")
] + [
    _scalafix_dialect_case("syntax_source3", "Source3.scala"),
    _scalafix_dialect_case("cross_built", "CrossBuilt.scala"),
]
