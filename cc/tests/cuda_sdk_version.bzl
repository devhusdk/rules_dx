"""Analysis check of clang-tidy on CUDA under a policy the CUDA toolchain cannot depend on."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//cc/private:clang_syntax.bzl", "clang_syntax_aspect")

visibility(["//core/quality/testdata/nvcc_syntax"])

_FLAG = "-target-sdk-version="

def _cuda_sdk_version_impl(ctx):
    env = analysistest.begin(ctx)
    actions = [a for a in analysistest.target_under_test(env).actions if a.mnemonic == "ClangTidy"]
    asserts.true(env, len(actions) > 0, "no ClangTidy action")
    for action in actions:
        versions = [arg for arg in action.argv if arg.startswith(_FLAG) and arg != _FLAG]
        asserts.equals(env, 1, len(versions), "CUDA SDK versions in %s" % action.argv)
    return analysistest.end(env)

_cuda_sdk_version_test = analysistest.make(
    _cuda_sdk_version_impl,
    config_settings = {
        str(Label("//config:workspace")): str(Label("//core/quality/testdata/nvcc_syntax:testonly_policy")),
        str(Label("//cuda/private/settings:static_runtime")): True,
    },
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

def cuda_sdk_version_test(name, library):
    """Asserts clang-tidy gets the CUDA SDK version of a testonly cuda_library under a testonly policy, which the toolchain must not depend on."""
    _cuda_sdk_version_test(name = name, size = "small", target_under_test = library + "_upstream")
