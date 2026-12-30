"""Unit tests for the toolchain() rows of a toolchains block."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":toolchain_rows.bzl", "toolchain_rows", "toolchains_error")

visibility("private")

# Why: lists platforms as data and restricts no target.
_ARM64 = ["@platforms//os:linux", "@platforms//cpu:aarch64"]

# Why: lists platforms as data and restricts no target.
_X86_64 = ["@platforms//os:linux", "@platforms//cpu:x86_64"]

# Why: lists platforms as data and restricts no target.
_WASM32 = ["@platforms//os:none", "@platforms//cpu:wasm32"]

def _platform(os, cpu, constraints, names, libc = {}):
    return {"constraints": constraints, "cpu": cpu, "libc": libc, "names": names, "os": os}

_MUSL = {"musl": {"constraints": ["@l//:musl"]}}

_TABLE = {
    "linux_arm64": _platform("linux", "arm64", _ARM64, {"cpu_name": "aarch64", "gnu": "gnu", "triple": "arm64-gnu"}, _MUSL),
    "linux_x86_64": _platform("linux", "x86_64", _X86_64, {"cpu_name": "x86_64", "gnu": "gnu", "triple": "x64-gnu"}),
    "web_wasm32": _platform("web", "wasm32", _WASM32, {"gnu": "mac", "triple": "aarch64-mac"}),
}

def _row(name, toolchain, exec = None, target = None, settings = None, type = "t"):
    return {
        "exec_compatible_with": exec,
        "name": name,
        "target_compatible_with": target,
        "target_settings": settings,
        "toolchain": toolchain,
        "toolchain_type": type,
    }

def _rows(spec):
    return toolchain_rows("x", spec, _TABLE)

def _error(spec):
    return toolchains_error("x", spec, _TABLE)

def _named(spec):
    return [(row["name"], row["toolchain"]) for row in _rows(spec)]

def _with(key, value):
    return {"platforms": ["linux_arm64"], "target": "@h_{platform}//:t", "type": "t"} | {key: value}

def toolchain_rows_tests(name):
    """Declares the unit tests of toolchain_rows.bzl."""
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "platform_names_fill_the_target_and_extras_get_their_own_type",
                _rows({
                    "extra": [{"name": "boot", "target": "@b//:{triple}", "type": "u"}],
                    "platforms": ["linux_arm64", "web_wasm32"],
                    "target": "@h//:{cpu}_{gnu}",
                    "type": "t",
                }),
                [
                    _row("r97_exec_boot_linux_arm64", "@b//:arm64-gnu", exec = _ARM64, type = "u"),
                    _row("r97_exec_boot_web_wasm32", "@b//:aarch64-mac", exec = _WASM32, type = "u"),
                    _row("r97_exec_linux_arm64", "@h//:arm64_gnu", exec = _ARM64),
                    _row("r97_exec_web_wasm32", "@h//:wasm32_mac", exec = _WASM32),
                ],
            ),
            expect_equal(
                "the_side_decides_which_compatible_lists_a_row_has",
                _rows({
                    "extra": [{"name": "run", "side": "exec", "target": "@h_{platform}//:run", "type": "u"}],
                    "platforms": ["linux_arm64"],
                    "side": "target",
                    "target": "@h_{platform}//:t",
                    "type": "t",
                }),
                [
                    _row("r97_exec_run_linux_arm64", "@h_linux_arm64//:run", exec = _ARM64, type = "u"),
                    _row("r97_target_linux_arm64", "@h_linux_arm64//:t", target = _ARM64),
                ],
            ),
            expect_equal(
                "a_kind_without_platforms_is_one_row_with_only_its_settings",
                _rows({"target": "@l//:one", "target_settings": ["@l//:on"], "type": "t"}),
                [_row("r99_x", "@l//:one", settings = ["@l//:on"])],
            ),
            expect_equal(
                "a_libc_row_adds_its_target_constraints_and_extras_inherit_settings",
                _rows({
                    "extra": [{"name": "cc", "target": "@h_{platform}//:cc", "target_settings": ["@l//:cc"], "type": "c"}],
                    "libc": ["musl"],
                    "platforms": ["linux_arm64"],
                    "side": "both",
                    "target": "@h_{platform}//:t",
                    "target_settings": ["@l//:on"],
                    "type": "t",
                }),
                [
                    _row("r96_linux_arm64_musl", "@h_linux_arm64_musl//:t", exec = _ARM64, target = _ARM64 + ["@l//:musl"], settings = ["@l//:on"]),
                    _row("r97_both_linux_arm64", "@h_linux_arm64//:t", exec = _ARM64, target = _ARM64, settings = ["@l//:on"]),
                    _row("r97_exec_cc_linux_arm64", "@h_linux_arm64//:cc", exec = _ARM64, settings = ["@l//:cc"], type = "c"),
                ],
            ),
            expect_equal(
                "variants_and_os_constraints_make_rows_more_specific",
                [(row["name"], row["target_compatible_with"], row["target_settings"]) for row in _rows({
                    "constraints": {"os": {"linux": ["@l//:os"]}},
                    "platforms": ["linux_arm64"],
                    "side": "target",
                    "target": "@h_{abi}//:t",
                    "type": "t",
                    "variants": {"abi": {"musl": {"constraints": ["@z//:musl"], "target_settings": ["@s//:musl"]}, "plain": {}}},
                })],
                [
                    ("r94_target_linux_arm64_musl", _ARM64 + ["@l//:os", "@z//:musl"], ["@s//:musl"]),
                    ("r96_target_linux_arm64_plain", _ARM64 + ["@l//:os"], None),
                ],
            ),
            expect_equal(
                "all_pairs_name_the_exec_platform_with_exec_placeholders",
                _named({
                    "pairs": "all",
                    "platforms": ["linux_arm64", "linux_x86_64"],
                    "side": "both",
                    "target": "@i//:{exec_cpu_name}_{cpu_name}_{exec_os}",
                    "type": "t",
                }),
                [
                    ("r97_both_linux_arm64", "@i//:aarch64_aarch64_linux"),
                    ("r97_both_linux_x86_64", "@i//:x86_64_x86_64_linux"),
                    ("r97_linux_arm64_to_linux_x86_64", "@i//:aarch64_x86_64_linux"),
                    ("r97_linux_x86_64_to_linux_arm64", "@i//:x86_64_aarch64_linux"),
                ],
            ),
            expect_equal(
                "a_cross_pair_takes_the_os_constraints_of_each_side",
                [(row["name"], row["exec_compatible_with"], row["target_compatible_with"]) for row in _rows({
                    "constraints": {"os": {"linux": ["@l//:abi"]}},
                    "cross": [["linux_arm64", "web_wasm32"]],
                    "platforms": ["linux_arm64"],
                    "side": "both",
                    "target": "@h_{platform}//:t",
                    "type": "t",
                })],
                [
                    ("r96_both_linux_arm64", _ARM64 + ["@l//:abi"], _ARM64 + ["@l//:abi"]),
                    ("r96_linux_arm64_to_web_wasm32", _ARM64 + ["@l//:abi"], _WASM32),
                ],
            ),
            expect_equal(
                "an_extra_with_empty_platforms_is_one_row",
                _named(_with("extra", [{"name": "odd", "platforms": [], "side": "target", "target": "@t//:{triple}", "type": "u", "variants": {"triple": {"x86_32-linux": {}}}}])),
                [("r97_exec_linux_arm64", "@h_linux_arm64//:t"), ("r99_target_odd_x86_32-linux", "@t//:x86_32-linux")],
            ),
            expect_equal("a_good_block_has_no_error", _error(_with("side", "both")), ""),
            expect_equal("an_unknown_platform", _error(_with("platforms", ["beos"])), "x: toolchains platform beos is not in platforms.json"),
            expect_equal("an_unfilled_placeholder", _error(_with("target", "@h//:{missing}")), "x: target @h//:{missing} has a placeholder that is not in its os, cpu, names or variants"),
            expect_equal("pairs_on_one_side", _error(_with("pairs", "all")), "x: toolchains pairs and cross need side both"),
            expect_equal("libc_without_platforms", _error({"libc": ["musl"], "target": "@h//:t", "type": "t"}), "x: toolchains libc needs platforms"),
            expect_equal("no_platforms_left", _error(_with("platforms", [])), "x: toolchains platforms is empty"),
            expect_equal(
                "two_rows_with_one_name",
                _error(_with("extra", [{"name": "a", "target": "@h//:u", "type": "u"}, {"name": "a", "target": "@h//:v", "type": "v"}])),
                "x: two toolchains are named r97_exec_a_linux_arm64",
            ),
        ],
    )
