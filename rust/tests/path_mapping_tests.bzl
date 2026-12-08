"""Analysis tests that Rustc actions under --experimental_output_paths=strip are path mapped, with no configuration path left in argv, and the same in the exec configuration."""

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

def _rustc_actions(target):
    """Returns the Rustc and RustcMetadata actions of a target by mnemonic."""
    return {a.mnemonic: a for a in target.actions if a.mnemonic in ["Rustc", "RustcMetadata"]}

def _path_mapping_impl(ctx):
    env = analysistest.begin(ctx)
    actions = _rustc_actions(analysistest.target_under_test(env)).values()
    asserts.true(env, len(actions) > 0, "no Rustc or RustcMetadata action")
    for action in actions:
        mapped = len([arg for arg in action.argv if "bazel-out/cfg/" in arg]) > 0
        asserts.true(env, mapped, "%s is not path mapped: %s" % (action.mnemonic, action.argv))
        asserts.equals(env, [], _config_paths(action.argv), "%s is path mapped but keeps configuration paths" % action.mnemonic)
    return analysistest.end(env)

_PATH_MAPPING_SETTINGS = {
    "//command_line_option:experimental_output_paths": "strip",
    str(Label("@rules_rust//rust/settings:cc_common_supports_path_mapping")): True,
}

path_mapping_test = analysistest.make(
    _path_mapping_impl,
    config_settings = _PATH_MAPPING_SETTINGS,
)

_ExecPairInfo = provider(doc = "A crate in the target and in the exec configuration.", fields = ["target", "exec"])

def _exec_pair_impl(ctx):
    return [_ExecPairInfo(target = ctx.attr.crate, exec = ctx.attr.exec_crate)]

_exec_pair = rule(
    implementation = _exec_pair_impl,
    doc = "Builds one crate in the target and in the exec configuration.",
    attrs = {
        "crate": attr.label(doc = "The crate in the target configuration."),
        "exec_crate": attr.label(cfg = "exec", doc = "The same crate in the exec configuration."),
    },
)

def _path_mapping_exec_impl(ctx):
    env = analysistest.begin(ctx)
    pair = analysistest.target_under_test(env)[_ExecPairInfo]
    target = _rustc_actions(pair.target)
    exec = _rustc_actions(pair.exec)
    asserts.equals(env, sorted(target.keys()), sorted(exec.keys()), "the exec crate runs other Rustc actions")
    for mnemonic, action in target.items():
        asserts.equals(env, action.argv, exec[mnemonic].argv, "%s argv differs in the exec configuration, so the two never share a cache entry" % mnemonic)
        asserts.equals(env, action.env, exec[mnemonic].env, "%s env differs in the exec configuration" % mnemonic)
    return analysistest.end(env)

path_mapping_exec_test = analysistest.make(
    _path_mapping_exec_impl,
    config_settings = _PATH_MAPPING_SETTINGS,
)

def path_mapping_tests(name, library, binary, proc_macro, env_file_library, cargo_env_library, size = "small"):
    """Fails when an rlib, binary, proc macro or crate with a generated or Cargo.toml env file is not path mapped cleanly, or a crate compiles differently as an exec tool."""
    path_mapping_test(name = name + "_library", target_under_test = library, size = size)
    path_mapping_test(name = name + "_binary", target_under_test = binary, size = size)
    path_mapping_test(name = name + "_proc_macro", target_under_test = proc_macro, size = size)
    path_mapping_test(name = name + "_env_file", target_under_test = env_file_library, size = size)
    path_mapping_test(name = name + "_cargo_env", target_under_test = cargo_env_library, size = size)
    tests = [name + "_library", name + "_binary", name + "_proc_macro", name + "_env_file", name + "_cargo_env"]
    for kind, crate in [("library", library), ("binary", binary)]:
        _exec_pair(name = name + "_" + kind + "_pair", crate = crate, exec_crate = crate, testonly = True)
        path_mapping_exec_test(name = name + "_" + kind + "_exec", target_under_test = name + "_" + kind + "_pair", size = size)
        tests.append(name + "_" + kind + "_exec")
    native.test_suite(
        name = name,
        tests = tests,
    )
