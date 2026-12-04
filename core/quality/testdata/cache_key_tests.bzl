"""Analysis test that real quality actions carry no workspace path or volatile env in their cache key."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/quality:bundles.bzl", "format", "lint")

visibility("private")

_VOLATILE = ["/home/", "/Users/", "/tmp/", "/var/", "execroot", "sandbox"]

def _volatile(text):
    """Returns the volatile markers in text, plus a leading slash for an absolute path."""
    found = [marker for marker in _VOLATILE if marker in text]
    return found + (["/"] if text.startswith("/") else [])

def _cache_key_impl(ctx):
    """Checks every DxRealQuality action has an empty env, relative argv and a path-free request file."""
    env = analysistest.begin(ctx)
    actions = analysistest.target_under_test(env).actions
    quality = [a for a in actions if a.mnemonic.startswith("DxRealQuality")]
    asserts.true(env, len(quality) > 0, "no DxRealQuality action on the target")
    for action in quality:
        asserts.equals(env, {}, dict(action.env or {}), "%s sets env" % action.mnemonic)
        for arg in action.argv:
            asserts.equals(env, [], _volatile(arg), "%s argv holds an absolute or volatile path: %s" % (action.mnemonic, arg))
    writes = [a for a in actions if a.mnemonic == "FileWrite" and a.outputs.to_list()[0].basename.endswith("-request.json")]
    asserts.true(env, len(writes) > 0, "no request file write on the target")
    for write in writes:
        asserts.equals(env, [], _volatile(write.content), "%s holds an absolute or volatile path" % write.outputs.to_list()[0].basename)
    return analysistest.end(env)

quality_cache_key_test = analysistest.make(
    _cache_key_impl,
    extra_target_under_test_aspects = [format, lint],
)
