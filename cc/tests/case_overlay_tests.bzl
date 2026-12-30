"""Tests of the case-insensitive overlay the clang-cl toolchain reads the Windows SDK through."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@bazel_skylib//rules:diff_test.bzl", "diff_test")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@bazel_skylib//rules/directory:directory.bzl", "directory")
load("@bazel_skylib//rules/directory:providers.bzl", "DirectoryInfo")
load("@bazel_skylib//rules/directory:subdirectory.bzl", "subdirectory")
load("@llvm//:case_insensitive_vfs.bzl", "case_insensitive_vfs_overlay")
load("//cc/private/toolchain/clang_cl:case_overlay.bzl", "case_overlay", "overlay_root")
load("//core:failure_test.bzl", "failure_test")
load("//core/testing:defs.bzl", "actions_test")

visibility("private")

_FILES = [
    "um/Windows.h",
    "um/windows.h",
    "um/WinBase.h",
    "um/GL/gl.h",
    "um/GL/Deep/GLU.h",
    "um/a_b.h",
    "um/aB.h",
    "shared/WinDef.h",
]

def _file(root, path):
    return {"external-contents": root + "/" + path, "name": path.rpartition("/")[2], "type": "file"}

def _overlay_impl(env, actions):
    asserts.equals(env, 1, len(actions))
    asserts.equals(env, [], actions[0].inputs.to_list())
    overlay = json.decode(actions[0].content)
    shared, um = [root["name"] for root in overlay["roots"]]
    asserts.true(env, shared.endswith("/shared"), shared)
    asserts.equals(env, shared.removesuffix("shared") + "um", um)
    asserts.equals(env, {
        "case-sensitive": False,
        "roots": [
            {"contents": [_file(shared, "WinDef.h")], "name": shared, "type": "directory"},
            {
                "contents": [
                    _file(um, "a_b.h"),
                    _file(um, "aB.h"),
                    {
                        "contents": [
                            {"contents": [_file(um, "GL/Deep/GLU.h")], "name": "Deep", "type": "directory"},
                            _file(um, "GL/gl.h"),
                        ],
                        "name": "GL",
                        "type": "directory",
                    },
                    _file(um, "WinBase.h"),
                    _file(um, "windows.h"),
                ],
                "name": um,
                "type": "directory",
            },
        ],
        "version": 0,
    }, overlay)

_overlay_test = actions_test(_overlay_impl)

def _overlay_root_subject_impl(ctx):
    overlay_root(ctx.attr.root[DirectoryInfo])
    return []

_overlay_root_subject = rule(
    implementation = _overlay_root_subject_impl,
    attrs = {"root": attr.label(mandatory = True, providers = [DirectoryInfo])},
)

def _tree_artifact_impl(ctx):
    output = ctx.actions.declare_directory(ctx.label.name + "/um")
    ctx.actions.run_shell(outputs = [output], command = "exit 1")
    return [DefaultInfo(files = depset([output]))]

_tree_artifact = rule(implementation = _tree_artifact_impl)

def _tree(name, files):
    for file in files:
        write_file(
            name = "{}_{}".format(name, file),
            testonly = True,
            out = "{}/{}".format(name, file),
            content = [],
            tags = ["manual"],
        )
    directory(
        name = name,
        testonly = True,
        srcs = ["{}/{}".format(name, file) for file in files],
        tags = ["manual"],
    )
    roots = {file.partition("/")[0]: None for file in files}
    for root in roots:
        subdirectory(
            name = "{}_{}".format(name, root),
            testonly = True,
            parent = ":" + name,
            path = "{}/{}".format(name, root),
            tags = ["manual"],
        )
    return [":{}_{}".format(name, root) for root in roots]

def case_overlay_tests(name):
    """Declares the tests that the overlay reads no file and equals the one of the generator in @llvm that reads the directories."""
    roots = _tree(name + "_tree", _FILES)
    case_overlay(
        name = name + "_written",
        testonly = True,
        roots = roots,
        tags = ["manual"],
    )
    _overlay_test(
        name = name + "_test",
        size = "small",
        target_under_test = ":" + name + "_written",
    )

    case_insensitive_vfs_overlay(
        name = name + "_generated",
        testonly = True,
        roots = roots,
        tags = ["manual"],
    )
    diff_test(
        name = name + "_generator_test",
        size = "small",
        file1 = ":" + name + "_generated",
        file2 = ":" + name + "_written",
        # Why: NTFS and default APFS keep only one of um/Windows.h and um/windows.h, so the generator, which lists the directory, sees either name.
        target_compatible_with = ["@platforms//os:linux"],
    )

    distinct = _tree(name + "_distinct_tree", [file for file in _FILES if file != "um/Windows.h"])
    case_overlay(
        name = name + "_distinct_written",
        testonly = True,
        roots = distinct,
        tags = ["manual"],
    )
    case_insensitive_vfs_overlay(
        name = name + "_distinct_generated",
        testonly = True,
        roots = distinct,
        tags = ["manual"],
    )
    diff_test(
        name = name + "_distinct_generator_test",
        size = "small",
        file1 = ":" + name + "_distinct_generated",
        file2 = ":" + name + "_distinct_written",
    )

    _tree_artifact(
        name = name + "_artifact",
        testonly = True,
        tags = ["manual"],
    )
    directory(
        name = name + "_artifact_directory",
        testonly = True,
        srcs = [":" + name + "_artifact"],
        tags = ["manual"],
    )
    for case, root, error in [
        ("ambiguous", _tree(name + "_ambiguous", ["um/Windows.h", "um/WINDOWS.h"])[0], "ambiguous case-insensitive entries WINDOWS.h, Windows.h"),
        ("tree_artifact", ":" + name + "_artifact_directory", "//cc/tests:{}_artifact: tree artifact ".format(name)),
    ]:
        _overlay_root_subject(
            name = "{}_{}_root".format(name, case),
            testonly = True,
            root = root,
            tags = ["manual"],
        )
        failure_test(
            name = "{}_{}_test".format(name, case),
            target = ":{}_{}_root".format(name, case),
            expected_failure_substring = error,
        )
