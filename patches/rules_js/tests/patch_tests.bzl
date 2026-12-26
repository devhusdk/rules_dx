"""Tests of the patches of npm packages that rules_js refuses."""

load("@aspect_rules_js//npm/private:utils.bzl", "utils")
load("@bazel_skylib//lib:unittest.bzl", "asserts", "unittest")

visibility("private")

_EDIT = """\
diff --git a/index.js b/index.js
index 1111111..2222222 100644
--- a/index.js
+++ b/index.js
@@ -1 +1 @@
-deleted file mode 100644
+GIT binary patch
"""

_DELETION = """\
diff --git a/lib/old.js b/lib/old.js
deleted file mode 100644
index 1111111..0000000
"""

_DELETION_WITH_HUNK = _DELETION + """\
--- a/lib/old.js
+++ /dev/null
@@ -1 +0,0 @@
-old
"""

_BINARY = """\
diff --git a/lib/icon.png b/lib/icon.png
index 1111111..2222222 100644
GIT binary patch
literal 1
IcmZPo000310RR91

literal 1
IcmZPo000310RR91

"""

def _errors(content, patch_args = ["-p1"], patch_tool = None):
    errors = []
    utils.check_patches(
        struct(
            attr = struct(patch_args = patch_args, patch_tool = patch_tool, patches = ["//:a.patch"]),
            read = lambda _patch: content,
        ),
        on_error = errors.append,
    )
    return errors

def _applied_patch_passes_test_impl(ctx):
    env = unittest.begin(ctx)
    for name, content in {
        "deletion with its lines": _DELETION_WITH_HUNK,
        "edit": _EDIT,
        "no git header": "--- index.js\n+++ index.js\n@@ -1 +1 @@\n-a\n+b\n",
    }.items():
        asserts.equals(env, [], _errors(content), name)
    for content in [_DELETION, _BINARY]:
        asserts.equals(env, [], _errors(content, patch_tool = "//:patch"), "patch tool")
        asserts.equals(env, [], _errors(content, patch_args = ["-p1", "--binary"]), "arguments for the patch program")
    return unittest.end(env)

applied_patch_passes_test = unittest.make(_applied_patch_passes_test_impl)

def _asserts_refused(env, entry, file):
    for name, content in {
        "alone": entry,
        "between edits": _EDIT + entry + _EDIT,
        "with Windows line endings": entry.replace("\n", "\r\n"),
    }.items():
        errors = _errors(content)
        asserts.equals(env, 1, len(errors), name)
        asserts.true(env, "//:a.patch" in errors[0] and " {} ".format(file) in errors[0].replace(",", " "), errors[0])

def _binary_entry_fails_test_impl(ctx):
    env = unittest.begin(ctx)
    _asserts_refused(env, _BINARY, "lib/icon.png")
    return unittest.end(env)

binary_entry_fails_test = unittest.make(_binary_entry_fails_test_impl)

def _deletion_without_hunk_fails_test_impl(ctx):
    env = unittest.begin(ctx)
    _asserts_refused(env, _DELETION, "lib/old.js")
    return unittest.end(env)

deletion_without_hunk_fails_test = unittest.make(_deletion_without_hunk_fails_test_impl)
