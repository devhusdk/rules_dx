"""Matrix JVM cases."""

load(":runner_matrix_tests.bzl", "matrix_case")

visibility("private")

JVM_CASES = [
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
        platforms = ["linux_x86_64"],
        stages = ["pmd;java;core/quality/testdata/profiles/java/Strict.java"],
    ),
    matrix_case(
        name = "matrix_java_spotbugs_profile",
        capability = "lint",
        tool = "spotbugs",
        binary = "//java/private/quality/tools:spotbugs",
        source_class = "java",
        src = "//core/quality/testdata/profiles/java:Strict.java",
        platforms = ["linux_x86_64"],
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
        name = "matrix_kotlin_detekt_test_paths",
        capability = "lint",
        tool = "detekt",
        binary = "//java/private/quality/tools:detekt",
        source_class = "kotlin",
        generated = {
            "matrix/detekttest/src/test/kotlin/Answer.kt": "package matrix.detekttest\n\n/** Answers. */\nclass Answer {\n    /** The answer. */\n    fun value(): Int = 4217\n}\n",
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
]
