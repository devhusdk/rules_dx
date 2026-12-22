"""Analysis tests that header parsing covers main-repo headers and skips external ones."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_actions_test")

visibility("private")

def _header_parses(actions):
    """Returns the headers that the actions compile on their own, named by their .processed outputs."""
    return [
        out.basename.removesuffix(".processed")
        for action in actions
        if action.mnemonic == "CppCompile"
        for out in action.outputs.to_list()
        if out.extension == "processed"
    ]

def _main_repo_check(env, actions):
    asserts.equals(env, ["bad.h"], _header_parses(actions), "the main-repo header is not parsed on its own")

def _external_check(env, actions):
    asserts.equals(env, [], _header_parses(actions), "external headers are parsed on their own")

_SETTINGS = {"//command_line_option:platforms": str(Label("//tools/platforms:linux_x86_64"))}

parse_headers_main_repo_test = platform_actions_test(_main_repo_check, config_settings = _SETTINGS)

parse_headers_external_test = platform_actions_test(_external_check, config_settings = _SETTINGS)
