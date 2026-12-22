# Copyright (c) Joby Aviation 2022
# Original authors: Thulio Ferraz Assis (thulio@aspect.dev), Aspect.dev
#
# Copyright (c) Thulio Ferraz Assis 2024
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
#
# Vendored from gcc_toolchain 0.13.0 with patches/gcc_toolchain/*.patch applied.

"""This module provides the definitions for registering a GCC toolchain for C and C++."""

load("@bazel_skylib//lib:dicts.bzl", "dicts")
load("//core/private:platform_constraints.bzl", "cell_constraints")
load("//core/private:toolchain_target.bzl", "toolchain_target")
load(":archives.bzl", "AUTO_BINARY_PREFIX", "TRIPLE_BINARY_PREFIXES", "gcc_toolchain")

visibility(["//cc/private/toolchain"])

_TOOLCHAIN_DECLARATION_ATTRS = {
    "extra_target_compatible_with": attr.label_list(
        doc = "Additional constraint_values appended to target_compatible_with of the toolchain," +
              " on top of the values from the target_compatible_with attribute (including its defaults)." +
              " Unlike target_compatible_with, {target_arch} is not rendered.",
        mandatory = False,
    ),
    "extra_target_settings": attr.label_list(
        doc = "Additional config_settings appended to target_settings of the toolchain, on top of" +
              " the target_settings attribute." +
              " Unlike target_settings, {target_arch} is not rendered.",
        mandatory = False,
    ),
    "target_compatible_with": attr.string_list(
        default = [
            "@platforms//os:linux",
            "@platforms//cpu:{target_arch}",
        ],
        doc = "constraint_values passed to target_compatible_with of the toolchain. {target_arch} is rendered to the target_arch attribute value.",
        mandatory = False,
    ),
    "target_settings": attr.string_list(
        default = [],
        doc = "config_settings passed to target_settings of the toolchain. {target_arch} is rendered to the target_arch attribute value.",
        mandatory = False,
    ),
}

def _sanitize_version(gcc_version):
    return gcc_version.replace(".", "_")

_HUB_ALIAS_TEMPLATE = '''alias(
    name = "{target}",
    actual = "{actual}",
)'''

def _gcc_toolchains_hub_impl(rctx):
    target_arch = rctx.attr.target_arch

    target_compatible_with = [
        v.format(target_arch = target_arch)
        for v in rctx.attr.target_compatible_with
    ]
    target_compatible_with.extend([str(c) for c in rctx.attr.extra_target_compatible_with])

    target_settings = [
        v.format(target_arch = target_arch)
        for v in rctx.attr.target_settings
    ]
    target_settings.extend([str(c) for c in rctx.attr.extra_target_settings])

    toolchain_repo = rctx.attr.toolchain_repo
    content = [_HUB_BUILD_FILE_HEADER]
    content.append(toolchain_target(
        name = "cc_toolchain",
        exec_compatible_with = cell_constraints("linux_x86_64"),
        target_compatible_with = target_compatible_with,
        target_settings = target_settings,
        toolchain = "@{}//:_cc_toolchain".format(toolchain_repo),
        toolchain_type = "@rules_cc//cc:toolchain_type",
    ).rstrip("\n"))
    for target in _HUB_ALIASED_TARGETS:
        content.append(_HUB_ALIAS_TEMPLATE.format(target = target, actual = "@{}//:{}".format(toolchain_repo, target)))

    rctx.file("BUILD.bazel", "\n\n".join(content) + "\n")
    return rctx.repo_metadata(reproducible = True)

_gcc_toolchains_hub = repository_rule(
    _gcc_toolchains_hub_impl,
    attrs = dicts.add(
        _TOOLCHAIN_DECLARATION_ATTRS,
        {
            "target_arch": attr.string(
                doc = "The target architecture the toolchains produce. E.g. x86_64.",
                mandatory = True,
            ),
            "toolchain_repo": attr.string(
                doc = "The repository holding the cc_toolchain.",
                mandatory = True,
            ),
        },
    ),
)

def gcc_declare_toolchain(
        name,
        target_arch,
        **kwargs):
    """Declares a `gcc_toolchain` for `gcc_version` and a hub repository `name` that aliases it."""
    binary_prefix = kwargs.pop("binary_prefix", None)
    if binary_prefix == None:
        if target_arch not in TRIPLE_BINARY_PREFIXES:
            fail("Unsupported target architecture: {}".format(target_arch))
        binary_prefix = AUTO_BINARY_PREFIX

    gcc_version = kwargs.pop("gcc_version")
    gcc_versions = kwargs.pop("gcc_versions")
    extra_target_compatible_with = kwargs.pop("extra_target_compatible_with", [])
    target_compatible_with = kwargs.pop("target_compatible_with", None)
    target_settings = kwargs.pop("target_settings", [])
    extra_target_settings = kwargs.pop("extra_target_settings", [])

    repo_mapping = kwargs.get("repo_mapping", None)

    extra_cflags = kwargs.pop("extra_cflags", [])
    extra_cxxflags = kwargs.pop("extra_cxxflags", [])
    extra_ldflags = kwargs.pop("extra_ldflags", [])
    extra_asmflags = kwargs.pop("extra_asmflags", [])
    extra_enabled_features = kwargs.pop("extra_enabled_features", [])
    extra_known_features = kwargs.pop("extra_known_features", [])
    includes = kwargs.pop("includes", [])

    toolchain_repo = "{}_{}".format(name, _sanitize_version(gcc_version))
    gcc_toolchain(
        name = toolchain_repo,
        binary_prefix = binary_prefix,
        extra_cflags = extra_cflags,
        extra_cxxflags = extra_cxxflags,
        extra_ldflags = extra_ldflags,
        extra_asmflags = extra_asmflags,
        extra_enabled_features = extra_enabled_features,
        extra_known_features = extra_known_features,
        includes = includes,
        gcc_version = gcc_version,
        gcc_versions = gcc_versions,
        target_arch = target_arch,
        **kwargs,
    )

    hub_kwargs = {}

    if target_compatible_with != None:
        hub_kwargs["target_compatible_with"] = target_compatible_with

    if repo_mapping != None:
        hub_kwargs["repo_mapping"] = repo_mapping

    _gcc_toolchains_hub(
        name = name,
        extra_target_compatible_with = extra_target_compatible_with,
        extra_target_settings = extra_target_settings,
        target_arch = target_arch,
        target_settings = target_settings,
        toolchain_repo = toolchain_repo,
        **hub_kwargs,
    )

_HUB_ALIASED_TARGETS = [
    "_cc_toolchain",
    "all_files",
    "ar",
    "ar_files",
    "as",
    "as_files",
    "cc_toolchain_config",
    "compiler_files",
    "coverage_files",
    "dwp_files",
    "gcc",
    "gcov",
    "include",
    "ld",
    "ld.bfd",
    "ld_files",
    "lib",
    "libasan",
    "liblsan",
    "libstdcxx",
    "libstdcxx_static",
    "libtsan",
    "libubsan",
    "linker_files",
    "lld_files",
    "nm",
    "objcopy",
    "objcopy_files",
    "objdump",
    "ranlib",
    "readelf",
    "strip",
    "strip_files",
]

_HUB_BUILD_FILE_HEADER = '''package(default_visibility = ["//visibility:public"])'''
