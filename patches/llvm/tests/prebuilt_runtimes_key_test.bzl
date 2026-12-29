"""Tests the key that binds prebuilt runtimes archives to the llvm module and its patches."""

load("@bazel_skylib//lib:unittest.bzl", "asserts", "unittest")
load("@llvm//prebuilt/runtimes:key.bzl", "prebuilt_runtimes_key", "sha256")

visibility("private")

def _sha256_test_impl(ctx):
    env = unittest.begin(ctx)
    asserts.equals(env, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", sha256(""))
    asserts.equals(env, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", sha256("abc"))
    asserts.equals(env, "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1", sha256("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"))
    asserts.equals(env, "7904967a0e6a83c7bb214427db00a7c4226502949c8e3495de4c29bbfe2c441c", sha256("\377\200\000\177" * 40))
    return unittest.end(env)

sha256_test = unittest.make(_sha256_test_impl)

def _key_test_impl(ctx):
    env = unittest.begin(ctx)
    root = prebuilt_runtimes_key("1.0", "20.1", ["+ \"@@//cc:a\"\n", "+b\n"])
    asserts.equals(env, root, prebuilt_runtimes_key("1.0", "20.1", ["+ \"@@rules_dx+//cc:a\"\n", "+b\n"]))
    asserts.equals(env, root, prebuilt_runtimes_key("1.0", "20.1", ["+ \"@@other~1.2//cc:a\"\n", "+b\n"]))
    for other in [
        prebuilt_runtimes_key("1.1", "20.1", ["+ \"@@//cc:a\"\n", "+b\n"]),
        prebuilt_runtimes_key("1.0", "20.2", ["+ \"@@//cc:a\"\n", "+b\n"]),
        prebuilt_runtimes_key("1.0", "20.1", ["+b\n", "+ \"@@//cc:a\"\n"]),
        prebuilt_runtimes_key("1.0", "20.1", ["+ \"@@//cc:a\"\n+b\n"]),
        prebuilt_runtimes_key("1.0", "20.1", ["+ \"@@//cc:a\"\n"]),
        prebuilt_runtimes_key("1.0", "20.1", ["+ \"@@//cc:b\"\n", "+b\n"]),
        prebuilt_runtimes_key("1.0", "20.1", ["@@ -1 +1 @@\n+ \"@@//cc:a\"\n", "+b\n"]),
    ]:
        asserts.false(env, other == root, "{} keys like {}".format(other, root))
    for diff in ["diff --git a/f b/f\n--- a/f\n+++ b/f\n+b\n", "--- a/f\n+++ b/f\n+b\n"]:
        plain = prebuilt_runtimes_key("1.0", "20.1", [diff])
        asserts.equals(env, plain, prebuilt_runtimes_key("1.0", "20.1", ["Upstream: held (a/b)\nWhy: c\n\n" + diff]))
        asserts.false(env, plain == prebuilt_runtimes_key("1.0", "20.1", [diff + "Why: c\n"]), "text below the first file is left out")
    return unittest.end(env)

key_test = unittest.make(_key_test_impl)
