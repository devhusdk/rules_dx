"""Matrix JVM cases."""

load(":runner_matrix_tests.bzl", "matrix_case")

visibility("private")

_DETEKT_ROOT = "package matrix\n\nfun first(value: Int): Int = value * 42\n\nfun second(value: Int): Int = value * 43\n"

def _detekt_root(name, config, files = {}, runner_failure = False):
    srcs = [config] + files.keys()
    return matrix_case(
        name = name,
        capability = "lint",
        tool = "detekt",
        binary = "//java/private/quality/tools:detekt",
        source_class = "kotlin",
        generated = {"matrix/DetektRoot.kt": _DETEKT_ROOT},
        config_tools = ["detekt"],
        config_files = [config],
        config_rels = ["config/detekt/detekt.yml"],
        toolfile_tools = ["detekt" for _ in srcs],
        toolfile_srcs = srcs,
        toolfile_rels = ["config/detekt/detekt.yml"] + files.values(),
        runner_failure = runner_failure,
    )

JVM_CASES = [
    matrix_case(
        name = "matrix_java_format_fail",
        rewrites = True,
        capability = "format",
        tool = "google_java_format",
        binary = "//java/private/quality/tools:google_java_format",
        source_class = "java",
        generated = {
            "matrix/FormatDirty.java": "final class FormatDirty { static int add(int a,int b){return a+b;} }\n",
        },
    ),
    matrix_case(
        name = "matrix_kotlin_format_fail",
        rewrites = True,
        capability = "format",
        tool = "ktfmt",
        binary = "//java/private/quality/tools:ktfmt",
        source_class = "kotlin",
        generated = {
            "matrix/KtfmtDirty.kt": "fun add(a:Int,b:Int):Int{return a+b}\n",
        },
    ),
    matrix_case(
        name = "matrix_scala_format_fail",
        rewrites = True,
        capability = "format",
        tool = "scalafmt",
        binary = "@dx_tools//:scalafmt",
        source_class = "scala",
        generated = {
            "matrix/ScalafmtDirty.scala": "object ScalafmtDirty { def add(a:Int,b:Int):Int=a+b }\n",
        },
    ),
    matrix_case(
        name = "matrix_java_pmd_ruleset",
        capability = "lint",
        tool = "pmd",
        binary = "//java/private/quality/tools:pmd",
        source_class = "java",
        src = ":real_dirty.java",
        config = ":pmd_cfg/pmd.xml",
    ),
    matrix_case(
        name = "matrix_java_spotbugs_pass",
        capability = "lint",
        tool = "spotbugs",
        binary = "//java/private/quality/tools:spotbugs",
        source_class = "java",
        generated = {
            "matrix/SpotbugsClean.java": "package matrix;\n\npublic final class SpotbugsClean {\n  private SpotbugsClean() {}\n\n  public static String hello(String name) {\n    return \"hello \" + name;\n  }\n}\n",
        },
        toolfile_tools = ["spotbugs"],
        toolfile_srcs = [":spotbugs_clean"],
        toolfile_rels = ["dx-spotbugs/owned/core/quality/testdata/libspotbugs_clean.jar"],
    ),
    matrix_case(
        name = "matrix_java_spotbugs_fail",
        capability = "lint",
        tool = "spotbugs",
        binary = "//java/private/quality/tools:spotbugs",
        source_class = "java",
        generated = {
            "matrix/SpotbugsDirty.java": "package matrix;\n\npublic final class SpotbugsDirty {\n  private SpotbugsDirty() {}\n\n  public static int length() {\n    String value = null;\n    return value.length();\n  }\n}\n",
        },
        toolfile_tools = ["spotbugs"],
        toolfile_srcs = [":spotbugs_dirty"],
        toolfile_rels = ["dx-spotbugs/owned/core/quality/testdata/libspotbugs_dirty.jar"],
    ),
    matrix_case(
        name = "matrix_java_pmd_profile",
        capability = "lint",
        tool = "pmd",
        binary = "//java/private/quality/tools:pmd",
        source_class = "java",
        src = "//core/quality/testdata/profiles/java:Strict.java",
        config = "//core/quality/configs/pmd:config.xml",
        stages = ["pmd;java;core/quality/testdata/profiles/java/Strict.java"],
    ),
    matrix_case(
        name = "matrix_java_spotbugs_profile",
        capability = "lint",
        tool = "spotbugs",
        binary = "//java/private/quality/tools:spotbugs",
        source_class = "java",
        src = "//core/quality/testdata/profiles/java:Strict.java",
        stages = ["spotbugs;java;core/quality/testdata/profiles/java/Strict.java"],
        toolfile_tools = ["spotbugs", "spotbugs"],
        toolfile_srcs = ["//core/quality/testdata/profiles/java:strict", "//core/quality/configs/spotbugs:config.xml"],
        toolfile_rels = ["dx-spotbugs/owned/core/quality/testdata/profiles/java/libstrict.jar", ""],
        args_tool = "spotbugs",
        args_values = ["max"],
        config_tools = ["spotbugs"],
        config_files = ["//core/quality/configs/spotbugs:config.xml"],
    ),
    matrix_case(
        name = "matrix_kotlin_detekt_profile",
        capability = "lint",
        tool = "detekt",
        binary = "//java/private/quality/tools:detekt",
        source_class = "kotlin",
        generated = {
            "matrix/detektstrict/Profile.kt": "package matrix.detektstrict\n\nfun double(value: Int): Int = value * 2\n",
        },
        config = "//core/quality/configs/detekt:config.yml",
    ),
    matrix_case(
        name = "matrix_kotlin_detekt_guards",
        capability = "lint",
        tool = "detekt",
        binary = "//java/private/quality/tools:detekt",
        source_class = "kotlin",
        generated = {
            "matrix/detektguards/Guards.kt": "package matrix.detektguards\n\n/** Guarded. */\nclass Guards {\n    /** Not done. */\n    fun pending(): Int = TODO()\n\n    /** Swallowed. */\n    fun swallowed(value: String): Int {\n        try {\n            return value.toInt()\n        } catch (error: IllegalStateException) {\n            return value.length\n        }\n    }\n}\n",
        },
        config = "//core/quality/configs/detekt:config.yml",
    ),
    matrix_case(
        name = "matrix_kotlin_detekt_types",
        capability = "lint",
        tool = "detekt",
        binary = "//java/private/quality/tools:detekt",
        source_class = "kotlin",
        generated = {
            "matrix/detekttypes/Types.kt": "package matrix.detekttypes\n\n/** Read. */\nfun length(value: String?): Int = value!!.length\n",
        },
        config_tools = ["detekt"],
        config_files = ["//core/quality/configs/detekt:config.yml"],
        toolfile_tools = ["detekt", "detekt"],
        toolfile_srcs = [
            "//core/quality/configs/detekt:config.yml",
            "@com_github_jetbrains_kotlin//:kotlin-stdlib",
        ],
        toolfile_rels = [
            "core/quality/configs/detekt/config.yml",
            "dx-detekt/aux/0-kotlin-stdlib.jar",
        ],
    ),
    _detekt_root(
        name = "matrix_kotlin_root_config",
        config = ":detekt_cfg/one_rule.yml",
    ),
    _detekt_root(
        name = "matrix_kotlin_root_baseline",
        config = ":detekt_cfg/one_rule.yml",
        files = {":detekt_cfg/baseline.xml": "detekt-baseline.xml"},
    ),
    _detekt_root(
        name = "matrix_kotlin_root_missing_plugin",
        config = ":detekt_cfg/plugin.yml",
        runner_failure = True,
    ),
]
