"""Analysis tests that Rustc actions under --experimental_output_paths=strip are path mapped, with no configuration path left in argv."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

def _config_paths(argv):
    """Returns the arguments that name an output path in a configuration directory other than the mapped `cfg`."""
    found = []
    for arg in argv:
        for part in arg.split("bazel-out/")[1:]:
            if not part.startswith("cfg/"):
                found.append(arg)
                break
    return found

def _path_mapping_impl(ctx):
    env = analysistest.begin(ctx)
    actions = [a for a in analysistest.target_under_test(env).actions if a.mnemonic in ["Rustc", "RustcMetadata"]]
    asserts.true(env, len(actions) > 0, "no Rustc or RustcMetadata action")
    for action in actions:
        mapped = len([arg for arg in action.argv if "bazel-out/cfg/" in arg]) > 0
        if ctx.attr.want_mapped:
            asserts.true(env, mapped, "%s is not path mapped: %s" % (action.mnemonic, action.argv))
        if ctx.attr.want_unmapped:
            asserts.false(env, mapped, "%s is path mapped: %s" % (action.mnemonic, action.argv))
        if mapped:
            asserts.equals(env, [], _config_paths(action.argv), "%s is path mapped but keeps configuration paths" % action.mnemonic)
    return analysistest.end(env)

path_mapping_test = analysistest.make(
    _path_mapping_impl,
    attrs = {
        "want_mapped": attr.bool(doc = "Whether every Rustc action must be path mapped, as an rlib is and, with cc_common_supports_path_mapping, a crate that links is."),
        "want_unmapped": attr.bool(doc = "Whether no Rustc action may be path mapped, as a crate reading a generated rustc_env_files file is not."),
    },
    config_settings = {
        "//command_line_option:experimental_output_paths": "strip",
    },
)

def path_mapping_tests(name, library, binary, proc_macro, env_file_library, size = "small"):
    """Checks that an rlib, a binary and a proc macro are path mapped cleanly, and that a crate with a generated env file is unmapped.

    Args:
        name: Name of the test suite.
        library: A `rust_library` from rules_rust.
        binary: A `rust_binary` from rules_rust.
        proc_macro: A `rust_proc_macro` from rules_rust.
        env_file_library: A `rust_library` from rules_rust with a generated `rustc_env_files` file.
        size: Size of each test.
    """
    path_mapping_test(name = name + "_library", target_under_test = library, want_mapped = True, size = size)
    path_mapping_test(name = name + "_binary", target_under_test = binary, want_mapped = True, size = size)
    path_mapping_test(name = name + "_proc_macro", target_under_test = proc_macro, want_mapped = True, size = size)
    path_mapping_test(name = name + "_env_file", target_under_test = env_file_library, want_unmapped = True, size = size)
    native.test_suite(
        name = name,
        tests = [name + "_library", name + "_binary", name + "_proc_macro", name + "_env_file"],
    )
