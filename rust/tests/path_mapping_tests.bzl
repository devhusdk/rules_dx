"""Tests that Rustc, Clippy, RustdocTest, CargoBuildScriptRun, GenProtoDescriptorSet and ProstGenProto actions under --experimental_output_paths=strip are path mapped, with no configuration path left in argv or env, the same in the exec configuration, and that the sandboxed ProstGenProto finds the libraries rustfmt loads."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("@rules_rust//extensions/prost/private:prost.bzl", "rust_prost_aspect")
load("@rules_rust//rust:rust_common.bzl", "BuildInfo")
load("//core:msvc_crt.bzl", "with_msvc_static_crt")
load("//core:target_toolchain.bzl", "TARGET_TOOLCHAINS", "target_toolchains")
load("//core/testing:defs.bzl", "target_test")
load("//rust/private/quality:rust_clippy.bzl", "dx_clippy_aspect")

visibility(["//rust/tests/conformance", "//rust/tests/fixtures/ambiguous_libs", "//rust/tests/fixtures/cc_optout", "//rust/tests/fixtures/consumer_native", "//rust/tests/fixtures/native_call", "//rust/tests/fixtures/prost_path_mapping"])

def _config_paths(values):
    """Returns the arguments or environment values that name an output path in a configuration directory other than the mapped `cfg`."""
    found = []
    for value in values:
        for part in value.split("bazel-out/")[1:]:
            if not part.startswith("cfg/"):
                found.append(value)
                break
    return found

_RUSTC = ["Rustc", "RustcMetadata"]

def _actions(target, mnemonics):
    """Returns the actions of a target with one of mnemonics, by mnemonic."""
    return {a.mnemonic: a for a in target.actions if a.mnemonic in mnemonics}

def _assert_mapped(env, actions, what):
    """Fails unless every action is path mapped with no configuration path left in argv or env."""
    asserts.true(env, len(actions) > 0, "no %s action" % what)
    for action in actions:
        mapped = len([arg for arg in action.argv if "bazel-out/cfg/" in arg]) > 0
        asserts.true(env, mapped, "%s is not path mapped: %s" % (action.mnemonic, action.argv))
        asserts.equals(env, [], _config_paths(action.argv), "%s is path mapped but keeps configuration paths" % action.mnemonic)
        asserts.equals(env, [], _config_paths(action.env.values()), "%s env names a configuration path, which Bazel does not map" % action.mnemonic)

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
    actions = _actions(target, ["Clippy"]).values()
    _assert_mapped(env, actions, "Clippy")
    for action in actions:
        remapped = [action.argv[i + 1] for i, arg in enumerate(action.argv) if arg == "--remap-canonical-path"]
        asserts.equals(env, ["clippy.toml"], [path.split("/")[-1] for path in remapped], "the canonical path of the Clippy config is not remapped: %s" % action.argv)

def _assert_unmapped(env, actions, what):
    asserts.true(env, len(actions) > 0, "no %s action" % what)
    for action in actions:
        mapped = [arg for arg in action.argv if "bazel-out/cfg/" in arg]
        asserts.equals(env, [], mapped, "%s is path mapped although it names a generated file by its configuration path" % action.mnemonic)

def _path_mapping_unmapped_impl(env, target):
    _assert_unmapped(env, _actions(target, _RUSTC).values(), "Rustc or RustcMetadata")

path_mapping_unmapped_test = target_test(
    _path_mapping_unmapped_impl,
    config_settings = _PATH_MAPPING_SETTINGS,
)

def _path_mapping_build_script_impl(env, target):
    _assert_mapped(env, _actions(target, ["CargoBuildScriptRun"]).values(), "CargoBuildScriptRun")

path_mapping_build_script_test = target_test(
    _path_mapping_build_script_impl,
    config_settings = _PATH_MAPPING_SETTINGS,
)

path_mapping_build_script_generated_cc_tool_test = target_test(
    _path_mapping_build_script_impl,
    config_settings = _PATH_MAPPING_SETTINGS | {
        "//command_line_option:extra_toolchains": [str(Label("//cc/tests/fixtures/external_toolchain:generated_tool_toolchain"))],
    },
)

def _path_mapping_build_script_unmapped_impl(env, target):
    _assert_unmapped(env, _actions(target, ["CargoBuildScriptRun"]).values(), "CargoBuildScriptRun")

path_mapping_build_script_unmapped_test = target_test(
    _path_mapping_build_script_unmapped_impl,
    config_settings = _PATH_MAPPING_SETTINGS,
)

path_mapping_clippy_test = target_test(
    _path_mapping_clippy_impl,
    config_settings = _PATH_MAPPING_SETTINGS | {
        str(Label("@rules_rust//rust/settings:clippy.toml")): str(Label("//cli:clippy.toml")),
    },
    extra_target_under_test_aspects = [dx_clippy_aspect],
)

path_mapping_clippy_generated_config_test = target_test(
    _path_mapping_clippy_impl,
    config_settings = _PATH_MAPPING_SETTINGS | {
        str(Label("@rules_rust//rust/settings:clippy.toml")): str(Label("//rust/tests/conformance:generated_clippy_config")),
    },
    extra_target_under_test_aspects = [dx_clippy_aspect],
)

def _path_mapping_doc_test_impl(env, target):
    _assert_mapped(env, _actions(target, ["RustdocTest"]).values(), "RustdocTest")

path_mapping_doc_test = target_test(
    _path_mapping_doc_test_impl,
    config_settings = _PATH_MAPPING_SETTINGS,
)

_ExecPairInfo = provider(doc = "A crate in the target and in the exec configuration.", fields = ["target", "exec"])

def _exec_pair_impl(ctx):
    return [_ExecPairInfo(target = ctx.attr.crate, exec = ctx.attr.exec_crate)]

_EXEC_PAIR_ATTRS = {
    "crate": attr.label(doc = "The crate in the target configuration."),
    "exec_crate": attr.label(cfg = "exec", doc = "The same crate in the exec configuration."),
}

_exec_pair = rule(
    implementation = _exec_pair_impl,
    doc = "Builds one crate in the target and in the exec configuration.",
    attrs = _EXEC_PAIR_ATTRS,
)

def _assert_same_in_exec(env, subject, mnemonics):
    pair = subject[_ExecPairInfo]
    target = _actions(pair.target, mnemonics)
    exec = _actions(pair.exec, mnemonics)
    asserts.true(env, len(target) > 0, "no %s action" % " or ".join(mnemonics))
    asserts.equals(env, sorted(target.keys()), sorted(exec.keys()), "the exec target runs other actions")
    for mnemonic, action in target.items():
        asserts.equals(env, action.argv, exec[mnemonic].argv, "%s argv differs in the exec configuration, so the two never share a cache entry" % mnemonic)
        asserts.equals(env, action.env, exec[mnemonic].env, "%s env differs in the exec configuration" % mnemonic)

def _path_mapping_exec_impl(env, subject):
    _assert_same_in_exec(env, subject, _RUSTC)

path_mapping_exec_test = target_test(
    _path_mapping_exec_impl,
    config_settings = _PATH_MAPPING_SETTINGS | {"//command_line_option:collect_code_coverage": False},
)

def _path_mapping_build_script_exec_impl(env, subject):
    _assert_same_in_exec(env, subject, ["CargoBuildScriptRun"])

path_mapping_build_script_exec_test = target_test(
    _path_mapping_build_script_exec_impl,
    config_settings = _PATH_MAPPING_SETTINGS | {"//command_line_option:collect_code_coverage": False},
)

def _path_mapping_doc_test_exec_impl(env, subject):
    _assert_same_in_exec(env, subject, ["RustdocTest"])

path_mapping_doc_test_exec_test = target_test(
    _path_mapping_doc_test_exec_impl,
    config_settings = _PATH_MAPPING_SETTINGS | {"//command_line_option:collect_code_coverage": False},
)

_FEATURES = ["//command_line_option:features", "//command_line_option:host_features"]

def _static_msvc_crt_impl(settings, _attr):
    return {setting: with_msvc_static_crt(settings[setting]) for setting in _FEATURES}

_static_msvc_crt = transition(
    implementation = _static_msvc_crt_impl,
    inputs = _FEATURES,
    outputs = _FEATURES,
)

_static_msvc_crt_exec_pair = rule(
    implementation = _exec_pair_impl,
    cfg = _static_msvc_crt,
    doc = "Builds one crate in the target and in the exec configuration, both with the static MSVC CRT.",
    attrs = _EXEC_PAIR_ATTRS,
)

def path_mapping_doc_test_exec_pair_test(name, doc_test, size = "small"):
    """Fails when doc_test runs rustdoc differently in the exec configuration, both with the static MSVC CRT, which .bazelrc gives exec tools alone."""
    _static_msvc_crt_exec_pair(name = name + "_pair", crate = doc_test, exec_crate = doc_test, testonly = True)
    path_mapping_doc_test_exec_test(name = name, target_under_test = name + "_pair", size = size)

def path_mapping_exec_pair_test(name, crate, size = "small"):
    """Fails when crate compiles differently as an exec tool."""
    _exec_pair(name = name + "_pair", crate = crate, exec_crate = crate, testonly = True)
    path_mapping_exec_test(name = name, target_under_test = name + "_pair", size = size)

def path_mapping_build_script_exec_pair_test(name, build_script, size = "small", target_compatible_with = []):
    """Fails when build_script runs differently for an exec tool."""
    _exec_pair(name = name + "_pair", crate = build_script, exec_crate = build_script, testonly = True, target_compatible_with = target_compatible_with)
    path_mapping_build_script_exec_test(name = name, target_under_test = name + "_pair", size = size, target_compatible_with = target_compatible_with)

_PROTO = ["GenProtoDescriptorSet", "ProstGenProto"]

_proto_exec_pair = rule(
    implementation = _exec_pair_impl,
    doc = "Builds one proto_library and its Prost crate in the target and in the exec configuration.",
    attrs = {
        "crate": attr.label(aspects = [rust_prost_aspect], doc = "The proto_library in the target configuration."),
        "exec_crate": attr.label(cfg = "exec", aspects = [rust_prost_aspect], doc = "The same proto_library in the exec configuration."),
    },
)

def _path_mapping_proto_exec_impl(env, subject):
    pair = subject[_ExecPairInfo]
    _assert_mapped(env, _actions(pair.target, _PROTO).values(), "GenProtoDescriptorSet or ProstGenProto")
    asserts.equals(env, sorted(_PROTO), sorted(_actions(pair.target, _PROTO).keys()), "the proto_library lacks a descriptor set or Prost action")
    _assert_same_in_exec(env, subject, _PROTO)

path_mapping_proto_exec_test = target_test(
    _path_mapping_proto_exec_impl,
    config_settings = _PATH_MAPPING_SETTINGS,
)

def path_mapping_proto_exec_pair_test(name, proto, size = "small"):
    """Fails when proto writes its descriptor set or generates its Prost crate differently as an exec tool, or without path mapping."""
    _proto_exec_pair(name = name + "_pair", crate = proto, exec_crate = proto, testonly = True)
    path_mapping_proto_exec_test(name = name, target_under_test = name + "_pair", size = size)

def _rustfmt_separate_libraries_impl(settings, _attr):
    return {TARGET_TOOLCHAINS: target_toolchains([Label("//core/tests/target_toolchains:rustfmt_separate_libraries")], settings[TARGET_TOOLCHAINS])}

_rustfmt_separate_libraries = transition(
    implementation = _rustfmt_separate_libraries_impl,
    inputs = [TARGET_TOOLCHAINS],
    outputs = [TARGET_TOOLCHAINS],
)

def _forward_files_impl(ctx):
    return [DefaultInfo(files = ctx.attr.crate[0][DefaultInfo].files)]

_with_rustfmt_separate_libraries = rule(
    implementation = _forward_files_impl,
    doc = "Builds a Prost crate with a rustfmt whose libraries sit in another directory than rustfmt, as rules_rs lays out rustfmt and rustc on Windows.",
    attrs = {"crate": attr.label(mandatory = True, cfg = _rustfmt_separate_libraries, doc = "The rust_prost_library.")},
)

def prost_rustfmt_libraries_test(name, crate, size = "small"):
    """Fails when the Prost action runs rustfmt without the directories of the libraries rustfmt loads on its PATH."""
    _with_rustfmt_separate_libraries(name = name + "_crate", crate = crate, testonly = True, tags = ["manual"])
    build_test(name = name, targets = [name + "_crate"], size = size)

def _build_script_flag_files_impl(ctx):
    info = ctx.attr.build_script[BuildInfo]
    return [DefaultInfo(files = depset([info.flags, info.linker_flags, info.link_search_paths, info.bin_link_flags, info.cdylib_link_flags]))]

build_script_flag_files = rule(
    implementation = _build_script_flag_files_impl,
    doc = "The files with the rustc flags that a build script prints.",
    attrs = {"build_script": attr.label(mandatory = True, providers = [BuildInfo], doc = "The build script target.")},
)

def path_mapping_tests(name, library, binary, proc_macro, env_file_library, source_path_env_library, generated_path_env_library, doc_test, size = "small"):
    """Fails when an rlib, binary, proc macro, crate with a generated env file or with a source file path in rustc_env, doc test, or the Clippy run of a library or binary, is not path mapped cleanly, when a crate with a generated file path in rustc_env is, or when a crate or doc test compiles differently as an exec tool."""
    path_mapping_test(name = name + "_library", target_under_test = library, size = size)
    path_mapping_test(name = name + "_binary", target_under_test = binary, size = size)
    path_mapping_test(name = name + "_proc_macro", target_under_test = proc_macro, size = size)
    path_mapping_test(name = name + "_env_file", target_under_test = env_file_library, size = size)
    path_mapping_test(name = name + "_source_path_env", target_under_test = source_path_env_library, size = size)
    path_mapping_unmapped_test(name = name + "_generated_path_env", target_under_test = generated_path_env_library, size = size)
    path_mapping_clippy_test(name = name + "_library_clippy", target_under_test = library, size = size)
    path_mapping_clippy_test(name = name + "_binary_clippy", target_under_test = binary, size = size)
    path_mapping_clippy_generated_config_test(name = name + "_generated_clippy_config", target_under_test = library, size = size)
    path_mapping_doc_test(name = name + "_doc_test", target_under_test = doc_test, size = size)
    path_mapping_doc_test_exec_pair_test(name = name + "_doc_test_exec", doc_test = doc_test, size = size)
    tests = [name + "_library", name + "_binary", name + "_proc_macro", name + "_env_file", name + "_source_path_env", name + "_generated_path_env", name + "_library_clippy", name + "_binary_clippy", name + "_generated_clippy_config", name + "_doc_test", name + "_doc_test_exec"]
    for kind, crate in [("library", library), ("binary", binary), ("source_path_env", source_path_env_library)]:
        path_mapping_exec_pair_test(name = name + "_" + kind + "_exec", crate = crate, size = size)
        tests.append(name + "_" + kind + "_exec")
    native.test_suite(
        name = name,
        tests = tests,
    )
