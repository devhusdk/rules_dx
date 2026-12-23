"""Analysis checks that a clang action declares the headers clang ships."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//cc/private:clang_syntax.bzl", "clang_syntax_aspect")

visibility(["//core/quality/testdata/nvcc_syntax", "//ocaml/tests"])

_FLAG = "-resource-dir="

def assert_resource_dir_declared(env, argv, inputs):
    """Asserts argv names one resource dir and the inputs hold its headers."""
    dirs = [arg.removeprefix(_FLAG) for arg in argv if arg.startswith(_FLAG)]
    asserts.equals(env, 1, len(dirs), "resource dirs in %s" % argv)
    for path in dirs:
        asserts.true(env, any([f.path == path or f.path.startswith(path + "/include/") for f in inputs.to_list()]), "the inputs do not hold " + path)

def _cuda_tidy_headers_impl(ctx):
    env = analysistest.begin(ctx)
    actions = [a for a in analysistest.target_under_test(env).actions if a.mnemonic == "ClangTidy"]
    asserts.true(env, len(actions) > 0, "no ClangTidy action")
    for action in actions:
        assert_resource_dir_declared(env, action.argv, action.inputs)
    return analysistest.end(env)

_cuda_tidy_headers_test = analysistest.make(
    _cuda_tidy_headers_impl,
    config_settings = {str(Label("//cuda/private/toolchain:static_runtime")): True},
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

def cuda_tidy_headers_test(name, library):
    """Asserts every clang-tidy action of a cuda_library reads clang's own headers from its inputs."""
    _cuda_tidy_headers_test(name = name, size = "small", target_under_test = library + "_upstream")
