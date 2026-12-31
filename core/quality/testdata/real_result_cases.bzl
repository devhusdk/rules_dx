"""Cases where the real aspect and runner run on a fixture and the result file is checked."""

load(":real_result_cases_beam.bzl", "BEAM_CASES")
load(":real_result_cases_check_targets.bzl", "CHECK_TARGET_CASES")
load(":real_result_cases_config.bzl", "CONFIG_CASES")
load(":real_result_cases_dependencies.bzl", "DEPENDENCY_CASES")
load(":real_result_cases_docs.bzl", "DOCS_CASES")
load(":real_result_cases_dotnet.bzl", "DOTNET_CASES")
load(":real_result_cases_folders.bzl", "FOLDER_CASES")
load(":real_result_cases_functional.bzl", "FUNCTIONAL_CASES")
load(":real_result_cases_go.bzl", "GO_CASES")
load(":real_result_cases_iac.bzl", "IAC_CASES")
load(":real_result_cases_jvm.bzl", "JVM_CASES")
load(":real_result_cases_native.bzl", "NATIVE_CASES")
load(":real_result_cases_rust.bzl", "RUST_CASES")
load(":real_result_cases_schema.bzl", "SCHEMA_CASES")
load(":real_result_cases_scripting.bzl", "SCRIPTING_CASES")
load(":real_results.bzl", "real_result_test")

visibility(["//core/..."])

REAL_RESULT_CASES = (NATIVE_CASES + GO_CASES + JVM_CASES + DOTNET_CASES + RUST_CASES + BEAM_CASES + FUNCTIONAL_CASES + SCRIPTING_CASES + IAC_CASES + SCHEMA_CASES + CONFIG_CASES + FOLDER_CASES + DOCS_CASES + DEPENDENCY_CASES)

def real_result_evidence(case):
    """Returns a matrix-shaped evidence case for one real-result case."""
    evidence = {
        "capability": case["capability"],
        "tool_names": [case["tool"]],
        "stages": [case["tool"] + ";" + case["class"] + ";" + case["name"]],
    }
    if "clean" in case:
        evidence["correct"] = ["%s:%s" % (case["capability"], run["tool"]) for run in case["clean"]]
    for flag in ["linux_x86_64", "linux_arm64", "macos_arm64", "windows_x86_64", "windows_arm64"]:
        if flag in case:
            evidence[flag] = case[flag]
    return evidence

def real_result_cases(name):
    """Instantiates every real-result case and a test_suite named name over them."""
    if not REAL_RESULT_CASES:
        fail("REAL_RESULT_CASES is empty")
    cases = REAL_RESULT_CASES + CHECK_TARGET_CASES
    for case in cases:
        real_result_test(
            name = case["name"],
            capability = case["capability"],
            clean = case.get("clean", []),
            target = case["target"],
            file_class = case["class"],
            config = case["config"],
            contains = case["contains"],
            absent = case["absent"],
            diagnostics = case.get("diagnostics", []),
            reported = case.get("reported", []),
            typecheck_subject = case.get("typecheck_subject", False),
            target_compatible_with = case.get("target_compatible_with"),
            linux_arm64 = case.get("linux_arm64", False),
            macos_arm64 = case.get("macos_arm64", False),
            windows_x86_64 = case.get("windows_x86_64", False),
            windows_arm64 = case.get("windows_arm64", False),
        )
    native.test_suite(name = name, tests = [":" + case["name"] for case in cases])
