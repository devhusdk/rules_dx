"""Analysis tests that Rustc and Clippy actions under --experimental_output_paths=strip are path mapped, with no configuration path left in argv, and the same in the exec configuration."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/private/testing:defs.bzl", "target_test")
load("//rust/private/quality:rust_clippy.bzl", "dx_clippy_aspect")

def _config_paths(argv):
    """Returns the arguments that name an output path in a configuration directory other than the mapped `cfg`."""
    found = []
    for arg in argv:
        for part in arg.split("bazel-out/")[1:]:
            if not part.startswith("cfg/"):
                found.append(arg)
                break
    return found

_RUSTC = ["Rustc", "RustcMetadata"]

def _actions(target, mnemonics):
    """Returns the actions of a target with one of mnemonics, by mnemonic."""
    return {a.mnemonic: a for a in target.actions if a.mnemonic in mnemonics}

def _assert_mapped(env, actions, what):
    """Fails unless every action is path mapped with no configuration path left in argv."""
    asserts.true(env, len(actions) > 0, "no %s action" % what)
    for action in actions:
        mapped = len([arg for arg in action.argv if "bazel-out/cfg/" in arg]) > 0
        asserts.true(env, mapped, "%s is not path mapped: %s" % (action.mnemonic, action.argv))
        asserts.equals(env, [], _config_paths(action.argv), "%s is path mapped but keeps configuration paths" % action.mnemonic)

def _path_mapping_impl(env, target):
    _assert_mapped(env, _actions(target, _RUSTC).values(), "Rustc or RustcMetadata")

_PATH_MAPPING_SETTINGS = {
    "//command_line_option:experimental_output_paths": "strip",
    str(Label("@rules_rust//rust/settings:cc_common_supports_path_mapping")): True,
}

path_mapping_test = target_test(
    _path_mapping_impl,
    config_settings = _PATH_MAPPING_SETTINGS,
)

def _path_mapping_clippy_impl(env, target):
    _assert_mapped(env, _actions(target, ["Clippy"]).values(), "Clippy")

def _path_mapping_unmapped_impl(env, target):
    actions = _actions(target, _RUSTC).values()
    asserts.true(env, len(actions) > 0, "no Rustc or RustcMetadata action")
    for action in actions:
        mapped = [arg for arg in action.argv if "bazel-out/cfg/" in arg]
        asserts.equals(env, [], mapped, "%s is path mapped although its env names a generated file by its configuration path" % action.mnemonic)

path_mapping_unmapped_test = target_test(
    _path_mapping_unmapped_impl,
    config_settings = _PATH_MAPPING_SETTINGS,
)

path_mapping_clippy_test = target_test(
    _path_mapping_clippy_impl,
    config_settings = _PATH_MAPPING_SETTINGS,
    extra_target_under_test_aspects = [dx_clippy_aspect],
)

def _build_script_dirs(action):
    """Returns the paths of the build script directories a Rustc action reads, whose paths flag files name."""
    return [f.path for f in action.inputs.to_list() if f.is_directory and (f.basename.endswith(".crf") or f.basename.endswith(".out_dir"))]

def _path_mapping_build_script_impl(env, target):
    actions = _actions(target, _RUSTC).values()
    asserts.true(env, len(actions) > 0, "no Rustc or RustcMetadata action")
    for action in actions:
        argv = action.argv
        substs = [argv[i + 1] for i in range(len(argv) - 1) if argv[i] == "--subst"]
        dirs = _build_script_dirs(action)
        asserts.true(env, len(dirs) > 0, "%s reads no build script directory" % action.mnemonic)
        for path in dirs:
            mapped = [s for s in substs if s.startswith(path + "=bazel-out/cfg/")]
            asserts.true(env, len(mapped) > 0, "%s has no path mapped --subst for %s, so a link search path into it stays unmapped: %s" % (action.mnemonic, path, substs))

path_mapping_build_script_test = target_test(
    _path_mapping_build_script_impl,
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

def _path_mapping_exec_impl(env, subject):
    pair = subject[_ExecPairInfo]
    target = _actions(pair.target, _RUSTC)
    exec = _actions(pair.exec, _RUSTC)
    asserts.equals(env, sorted(target.keys()), sorted(exec.keys()), "the exec crate runs other Rustc actions")
    for mnemonic, action in target.items():
        asserts.equals(env, action.argv, exec[mnemonic].argv, "%s argv differs in the exec configuration, so the two never share a cache entry" % mnemonic)
        asserts.equals(env, action.env, exec[mnemonic].env, "%s env differs in the exec configuration" % mnemonic)

path_mapping_exec_test = target_test(
    _path_mapping_exec_impl,
    config_settings = _PATH_MAPPING_SETTINGS | {"//command_line_option:collect_code_coverage": False},
)

def path_mapping_tests(name, library, binary, proc_macro, env_file_library, source_path_env_library, generated_path_env_library, size = "small"):
    """Fails when an rlib, binary, proc macro, crate with a generated env file or with a source file path in rustc_env, or the Clippy run of a library or binary, is not path mapped cleanly, when a crate with a generated file path in rustc_env is, or when a crate compiles differently as an exec tool."""
    path_mapping_test(name = name + "_library", target_under_test = library, size = size)
    path_mapping_test(name = name + "_binary", target_under_test = binary, size = size)
    path_mapping_test(name = name + "_proc_macro", target_under_test = proc_macro, size = size)
    path_mapping_test(name = name + "_env_file", target_under_test = env_file_library, size = size)
    path_mapping_test(name = name + "_source_path_env", target_under_test = source_path_env_library, size = size)
    path_mapping_unmapped_test(name = name + "_generated_path_env", target_under_test = generated_path_env_library, size = size)
    path_mapping_clippy_test(name = name + "_library_clippy", target_under_test = library, size = size)
    path_mapping_clippy_test(name = name + "_binary_clippy", target_under_test = binary, size = size)
    tests = [name + "_library", name + "_binary", name + "_proc_macro", name + "_env_file", name + "_source_path_env", name + "_generated_path_env", name + "_library_clippy", name + "_binary_clippy"]
    for kind, crate in [("library", library), ("binary", binary), ("source_path_env", source_path_env_library)]:
        _exec_pair(name = name + "_" + kind + "_pair", crate = crate, exec_crate = crate, testonly = True)
        path_mapping_exec_test(name = name + "_" + kind + "_exec", target_under_test = name + "_" + kind + "_pair", size = size)
        tests.append(name + "_" + kind + "_exec")
    native.test_suite(
        name = name,
        tests = tests,
    )
