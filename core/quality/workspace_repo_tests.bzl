"""Unit tests of what @dx_workspace holds for a workspace."""

load("//config:tool_defaults.bzl", "TOOL_DEFAULTS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":tools.bzl", "TOOLS")
load(":workspace_repo.bzl", "CLIPPY_FILES", "config_candidates", "config_target", "flag_tools", "folder_files", "go_line_version", "imported_packages", "is_unreadable", "layout_policy", "links_package", "normalized", "off_flags", "owned_folders", "owned_root", "package_folders", "plain_json", "provided_reference", "referenced_paths", "refused_settings", "root_problem", "selected_tools", "tool_binding", "with_companions", "workspace_build", "workspace_defs")

visibility(["//core/quality/tests"])

_DEFAULTS = {
    "css": {"format": [], "lint": ["ast_grep"], "typecheck": []},
    "lua": {"format": ["stylua"], "lint": ["selene"], "typecheck": []},
    "python": {"format": ["ruff"], "lint": ["ruff", "typos"], "typecheck": ["ty"]},
    "shell": {"format": ["shfmt"], "lint": ["shellcheck"], "typecheck": []},
    "toml": {"format": ["tombi"], "lint": [], "typecheck": []},
}

_BUILD = """load("@rules_dx//core:defs.bzl", "dx_generated_policy", "dx_tool_config")
load("@rules_dx//core/quality:go_versions.bzl", "go_versions")
load("@rules_dx//core/quality:unbound_reference.bzl", "unbound_reference")

package(default_visibility = ["//visibility:public"])

dx_tool_config(
    name = "ruff",
    src = "ruff.toml",
    allow_generated = True,
    data = ["lint/base.toml"],
    nested = {
        "a/b.toml": "a,c",
        "a/ruff.toml": "a",
        "c/ruff.toml": "c",
        "ruff_unbound_0": "c",
    },
    tool = "ruff",
)

unbound_reference(
    name = "ruff_unbound_0",
    message = "no more",
)

dx_tool_config(
    name = "vale",
    src = ".vale.ini",
    allow_generated = True,
    data = ["vale_unbound"],
    tool = "vale",
)

unbound_reference(
    name = "vale_unbound",
    message = "no \\"styles\\"\\nno `more`",
)

filegroup(
    name = "clippy_config",
    srcs = ["clippy.toml"],
)

filegroup(
    name = "nested_clippy_configs",
    srcs = [
        ":@b/.clippy.toml",
        "a/clippy.toml",
    ],
)

filegroup(
    name = "license_inventory",
    srcs = ["inventory/license.toml"],
)

go_versions(
    name = "go_versions",
    versions = {
        "": "1.15",
        "a": "1.22.3",
    },
)

dx_generated_policy(
    name = "policy",
    families = {
        "python": {
            "disabled": [
                "format",
                "typecheck",
            ],
            "lint": ["ruff"],
        },
    },
)
"""

_TOML = """# extend = "comment.toml"
extend = "lint/base.toml"

[lint]
extend = "table.toml"
"""

_NESTED = {
    "a": tool_binding("a/ruff.toml", ["a/b.toml", "lint/base.toml"]),
    "c": tool_binding("c/ruff.toml", ["a/b.toml"], ["no more"]),
}

_WRAPPED = """dart_config(
    name = "options",
    src = "analysis_options.yaml",
    deps = ["@pub_deps//:lints"],
)

dx_tool_config(
    name = "ruff",
    src = "ruff.toml",
    tool = "ruff",
)

dart_config(
    name = "other",
    src = ":other.yaml",
)
"""

_NESTED_PACKAGES = {
    "a": tool_binding("a/eslint.config.mjs", packages = ["@@//:node_modules/one", "@@//a:node_modules/@acme/two"]),
    "c": tool_binding("c/eslint.config.mjs", packages = ["@@//a:node_modules/@acme/two"]),
}

_MANIFEST = json.encode({"dependencies": {"one": "1.0.0"}, "devDependencies": {"@acme/two": "1.0.0"}, "name": "three"})

_RULESET = """<?xml version="1.0"?>
<ruleset name="Acme">
    <!-- <rule ref="./no.xml"/> <autoload>no.php</autoload> -->
    <arg name="basepath" value="."/>
    <arg value="sp"/>
    <arg value="a>b" name='bootstrap'/>
    <autoload>load.php</autoload>
    <config name="testVersion" value="8.3-"/>
    <config name="installed_paths" value="vendor/acme"/>
    <file>src/app</file>
    <rule ref="./sniffs/Acme"/><rule ref = 'tools/more.xml'><exclude name="Acme.Names"/></rule>
    <rule
        ref="base.xml"
    />
    <rule ref="PSR12"/>
    <rule ref="Generic.PHP.LowerCaseConstant"><properties><property name="path" value="./a/b"/></properties></rule>
    <rule ref="../up.xml"/>
    <rule ref=".."/>
</ruleset>
"""

_COMMENTED = """// "extends": "./no.json"
{
  /* a, } */
  "$schema": "https://biomejs.dev/schema.json", // "x"
  "quote": "a \\"// b",
  "extends": ["./yes.json",],
}
"""

_JS = """// import no from "./no.mjs";
import base from "./.cache/dx/config/eslint/base.mjs";
import plugin from "eslint-plugin-vue";
import {
  first,
} from './multi.mjs';
import "../side.js";
import { defineConfig } from "eslint/config";
import scoped from '@acme/eslint-plugin/flat';
import path from "node:path";
import alias from "#alias";
const lazy = await import("./lazy.mjs");
const old = require('./old.cjs');
export * from "./again.mjs"; export { default } from "./twice.mjs";
export default [...base, { files: ["./src/**"], rules: { quotes: ["error", "double"] } }];
"""

_LAYOUT_TOOLS = [
    struct(id = "sniff", config = struct(files = ["ruleset.xml"], suffixes = [".xml"], sets_layout = "php")),
    struct(id = "pretty", config = struct(files = [".prettyrc"], suffixes = [".prettyrc"], sets_layout = "")),
]

def workspace_repo_unit_tests(name):
    ids = [tool.id for tool in TOOLS]
    configs = {tool.id: config_candidates(tool.config) for tool in TOOLS}
    biome = [tool.config for tool in TOOLS if tool.id == "biome"][0]
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "every tool flag names tools of the table or is never off",
                [flag for flag in TOOL_DEFAULTS if [tool for tool in flag_tools(flag) or [] if tool not in ids]],
                [],
            ),
            expect_equal(
                "the Go version of a go.mod is the one of its go line, and 1.16 without one",
                [go_line_version(text) for text in ["module a\n\ngo 1.15\n", "go 1.22.3 // lowest\r\ntoolchain go1.26.0\r\n", "// go 1.10\nmodule go\n"]],
                ["1.15", "1.22.3", "1.16"],
            ),
            expect_equal(
                "a detected family runs its default tools",
                selected_tools(["python"], {}, _DEFAULTS),
                ["ruff", "ty", "typos"],
            ),
            expect_equal(
                "a policy replaces the tools of a family, adds one and turns one off",
                selected_tools(["extra", "python", "shell"], {"families": {"extra": {"lint": ["vale"]}, "python": {"lint": ["ruff"]}, "shell": {}}}, _DEFAULTS),
                ["ruff", "vale"],
            ),
            expect_equal(
                "an owned ruleset turns the default formatter of its family off, unless the formatter has an owned config or the policy names the family",
                [
                    layout_policy(families, policy, owned, _LAYOUT_TOOLS, {"php": {"format": ["pretty"], "lint": ["sniff"]}})
                    for families, policy, owned in [
                        (["php"], {}, ["ruleset.xml"]),
                        (["php"], {}, []),
                        (["php"], {}, ["ruleset.xml", ".prettyrc"]),
                        (["css"], {}, ["ruleset.xml"]),
                        (["php"], {"families": {"php": {"format": ["pretty"]}}}, ["ruleset.xml"]),
                    ]
                ],
                [
                    {"families": {"php": {"format": [], "lint": ["sniff"]}}},
                    {},
                    {},
                    {},
                    {"families": {"php": {"format": ["pretty"]}}},
                ],
            ),
            expect_equal(
                "a tool flag is off only when no selected tool runs its binary",
                [flag in off_flags(["errcheck", "ruff"]) for flag in ["tool_golint", "tool_helm", "tool_ruff", "tool_trivy", "tool_ty"]],
                [False, False, False, True, True],
            ),
            expect_equal(
                "ast_grep and tombi are off until a detected family uses them",
                [
                    [flag in off_flags(selected_tools(families, policy, _DEFAULTS)) for flag in ["tool_ast_grep", "tool_tombi"]]
                    for families, policy in [
                        (["lua"], {}),
                        (["css", "lua"], {}),
                        (["lua", "toml"], {}),
                        (["lua"], {"families": {"css": {"lint": ["ast_grep"]}, "toml": {"lint": ["tombi"]}}}),
                        (["python", "toml"], {"families": {"python": {"lint": ["ast_grep"]}, "toml": {"format": ["taplo"]}}}),
                    ]
                ],
                [[True, True], [False, True], [True, False], [True, True], [False, True]],
            ),
            expect_equal(
                "a tool binds root files of its own suffix, never a shared manifest",
                [configs["ruff"], configs["clippy"]],
                [[".ruff.toml", "ruff.toml"], []],
            ),
            expect_equal(
                "TOML references count above the first table, outside comments",
                referenced_paths("toml:extend", _TOML),
                ["lint/base.toml"],
            ),
            expect_equal(
                "a dotted TOML reference is a key of that table",
                referenced_paths("toml:lint.extend", _TOML + "[other]\nextend = \"no.toml\"\n[ lint ] # again\nextend = \"more.toml\"\n"),
                ["table.toml", "more.toml"],
            ),
            expect_equal(
                "the standard libraries of selene are names joined by a plus",
                [
                    referenced_paths("std:toml:std", "std = \"lua53+std/acme\" # why\n[selene]\nstd = \"no\"\n"),
                    referenced_paths("std:toml:selene.base", "base = \"no\"\n[selene]\nbase = \"own\"\n"),
                    referenced_paths("std:yaml:base", "---\nbase: lua51+own\n"),
                ],
                [["lua53", "std/acme"], ["own"], ["lua51", "own"]],
            ),
            expect_equal(
                "a supplied name is no start of another name",
                [
                    provided_reference(struct(config = struct(provided = ["lua51"]), id = "tool"), value, value)
                    for value in ["lua51", "lua51.toml", "lua51_acme"]
                ],
                [(True, ""), (False, ""), (False, "")],
            ),
            expect_equal(
                "INI references are comma lists with keys of any case",
                referenced_paths("ini:StylesPath", "; StylesPath = old\nstylespath = styles, more\n"),
                ["styles", "more"],
            ),
            expect_equal(
                "JSON references are a string or a list and leave out packages",
                [
                    referenced_paths("json:extends", text)
                    for text in [
                        "{\"extends\": \"./configs/base.json\"}",
                        "{\"extends\": [\"configs/base.jsonc\", \"@acme/biome\", \"../up\"]}",
                        "{\"extends\": \"//\"}",
                        "{\"files\": {\"extends\": \"./nested.json\"}}",
                        "not json",
                    ]
                ],
                [["./configs/base.json"], ["configs/base.jsonc", "../up"], [], [], []],
            ),
            expect_equal(
                "JSON configs may hold comments and trailing commas",
                [referenced_paths("json:extends", _COMMENTED), json.decode(plain_json(_COMMENTED))["quote"]],
                [["./yes.json"], "a \"// b"],
            ),
            expect_equal(
                "YAML references are the scalar or the list of a top-level key",
                [
                    referenced_paths("yaml:inherit_from", text)
                    for text in [
                        "inherit_from: .rubocop_todo.yml # baseline\r\n",
                        "\"inherit_from\": 'a b.yml'\n",
                        "inherit_from:\n  a.yml\n",
                        "---\ninherit_from:\n- a.yml\n\n# - no.yml\n- \"b.yml\" # why\nrequire:\n- c\n",
                        "inherit_from:\n  - a.yml\n  -\n    b.yml\nAllCops:\n  Exclude:\n    - no.yml\n",
                        "inherit_from: [a.yml, 'b.yml']\n",
                        "inherit_from: [\n  a.yml, # one\nb.yml,\n]\nrequire: c\n",
                        "AllCops:\n  inherit_from: no.yml\n",
                        "inherit_from: ~\ninherit_mode:\n  merge:\n    - Exclude\n",
                        "# inherit_from: no.yml\n",
                    ]
                ],
                [[".rubocop_todo.yml"], ["a b.yml"], ["a.yml"], ["a.yml", "b.yml"], ["a.yml", "b.yml"], ["a.yml", "b.yml"], ["a.yml", "b.yml"], [], [], []],
            ),
            expect_equal(
                "with a suffix, YAML references are the relative paths",
                referenced_paths("yaml:require:.rb", "require:\n  - rubocop-rails\n  - ./lib/cop\n  - ../cop.rb\n  - <%= cop %>\n"),
                ["./lib/cop.rb", "../cop.rb", "<%= cop %>"],
            ),
            expect_equal(
                "a YAML reference that is no plain path is kept and marked",
                [
                    [is_unreadable("yaml:inherit_from", value) for value in referenced_paths("yaml:inherit_from", "inherit_from:" + text)]
                    for text in [
                        " config/*.yml",
                        "\n  - a.yml\n  - https://example.com/a.yml\n",
                        " &shared\n  - a.yml\n",
                        " *shared",
                        " |\n  a.yml\n",
                        " [<%= name %>, a.yml]",
                        "\n<% names.each do |name| %>\n  - a.yml\n<% end %>\n",
                    ]
                ],
                [[True], [False, True], [True], [True], [True], [True, False], [True]],
            ),
            expect_equal(
                "NEON references are the scalar or the list of a top-level key",
                [
                    referenced_paths("neon:includes", text)
                    for text in [
                        "includes:\n\t- a.neon # why\n\t- 'b c.neon'\nparameters:\n\tpaths:\n\t\t- no\n",
                        "includes = [a.neon, b.neon]\n",
                        "includes: [\n\ta.neon\n\tb.neon, c.neon\n]\n",
                        "\"includes\":[a.neon]\n",
                        "includes!:\n- a.neon\n",
                        "  includes:\n    - a.neon\n  parameters:\n    level: 5\n",
                        "parameters:\n\tincludes:\n\t\t- no.neon\n",
                        "# includes: [no.neon]\n",
                        "",
                    ]
                ],
                [["a.neon", "b c.neon"], ["a.neon", "b.neon"], ["a.neon", "b.neon", "c.neon"], ["a.neon"], ["a.neon"], ["a.neon"], [], [], []],
            ),
            expect_equal(
                "a dotted NEON reference is a key below another key",
                [
                    referenced_paths("neon:parameters.bootstrapFiles", text)
                    for text in [
                        "parameters:\n\tlevel: 5\n\n\tbootstrapFiles:\n\t\t- a.php\n\t\t- b.php\n\tpaths:\n\t\t- no\n",
                        "parameters:\n    bootstrapFiles: [a.php]\nservices:\n    bootstrapFiles: [no.php]\n",
                        "parameters:\n\tnested:\n\t\tbootstrapFiles: [no.php]\n",
                        "bootstrapFiles: [no.php]\n",
                        "parameters:\n",
                        "parameters: {level: 5}\n",
                    ]
                ],
                [["a.php", "b.php"], ["a.php"], [], [], [], []],
            ),
            expect_equal(
                "a NEON reference that is no plain path is kept and marked",
                [
                    [is_unreadable("neon:parameters.scanFiles", value) for value in referenced_paths("neon:parameters.scanFiles", text)]
                    for text in [
                        "parameters:\n\tscanFiles:\n\t\t- a.php\n\t\t- %rootDir%/b.php\n",
                        "parameters:\n\tscanFiles: [env(FILE)]\n",
                        "parameters: {scanFiles: [a.php], level: 5}\n",
                        "parameters: {\n\tscanFiles: [a.php]\n}\n",
                        "{parameters: {scanFiles: [a.php]}}\n",
                    ]
                ],
                [[False, True], [True], [True], [True], [True]],
            ),
            expect_equal(
                "dx supplies some references, and names them when it lacks another one beside them",
                [
                    provided_reference(struct(config = struct(provided = ["vendor/acme/one/", "phar://tool.phar/"]), id = "tool"), value, path)
                    for value, path in [
                        ("../vendor/acme/one/rules.neon", "vendor/acme/one/rules.neon"),
                        ("phar://tool.phar/conf/more.neon", "phar:/tool.phar/conf/more.neon"),
                        ("vendor/acme/two/rules.neon", "vendor/acme/two/rules.neon"),
                        ("vendored/a.neon", "vendored/a.neon"),
                        ("../../a.neon", None),
                    ]
                ],
                [(True, ""), (True, ""), (False, "the tool of dx does not have it, only vendor/acme/one/"), (False, ""), (False, "")],
            ),
            expect_equal(
                "JavaScript references are the relative files a config imports",
                referenced_paths("js", _JS),
                ["./.cache/dx/config/eslint/base.mjs", "./multi.mjs", "../side.js", "./lazy.mjs", "./old.cjs", "./again.mjs", "./twice.mjs"],
            ),
            expect_equal(
                "biome takes a config below the root for a second root config unless it says otherwise",
                [
                    root_problem(biome, path, text) != ""
                    for path, text in [
                        ("web/biome.json", "{}"),
                        ("web/biome.jsonc", "{\"root\": true, /* c */}"),
                        ("web/biome.json", "{\"extends\": [\"../biome.json\"]}"),
                        ("web/biome.json", "{\"root\": false}"),
                        ("web/biome.json", "{\"extends\": \"//\"}"),
                        ("web/biome.json", "not json"),
                        ("web/.biome.json", "{}"),
                    ]
                ],
                [True, True, True, False, False, False, False],
            ),
            expect_equal(
                "the rules of a PHP_CodeSniffer ruleset that name a path are references",
                referenced_paths("phpcs", _RULESET),
                ["./sniffs/Acme", "tools/more.xml", "base.xml", "../up.xml", ".."],
            ),
            expect_equal(
                "a PHP_CodeSniffer ruleset may not load more PHP code",
                refused_settings("phpcs", _RULESET),
                ["<autoload>", "<arg name=\"bootstrap\">", "<config name=\"installed_paths\">"],
            ),
            expect_equal(
                "a clang-tidy config may not inherit from a folder above the workspace",
                [
                    refused_settings("yaml:InheritParentConfig", text)
                    for text in [
                        "---\nChecks: '-*'\nInheritParentConfig: true # above\n",
                        "InheritParentConfig: false\n",
                        "# InheritParentConfig: true\nChecks: '-*'\n",
                    ]
                ],
                [["InheritParentConfig: true"], [], []],
            ),
            expect_equal(
                "includes and rules that scalafix would fetch or compile are refused",
                [
                    refused_settings("hocon", text)
                    for text in [
                        "include \"a.conf\"\ninclude required(file(\"b.conf\"))\n",
                        "rules = [\n  RemoveUnused, \"file:rules/A.scala\"\n  \"github:o/r\" // \"file:c\"\n]\n",
                        "rules += \"dependency:A@o:a:1\"\ntriggered.rules = [\"https://x.y/A.scala\"]\n",
                        "rules = \"github:o/r\"\nmessage = \"https://x.y\"\n",
                        "# include \"a.conf\"\nrules = [DisableSyntax]\nDisableSyntax.regex = [{ pattern = \"include\", message = \"https://x.y\" }]\n",
                    ]
                ],
                [
                    ["include \"a.conf\"", "include \"b.conf\""],
                    ["file:rules/A.scala", "github:o/r"],
                    ["dependency:A@o:a:1", "https://x.y/A.scala"],
                    ["github:o/r"],
                    [],
                ],
            ),
            expect_equal(
                "a Credo config may not load plugins or checks",
                [
                    refused_settings("credo", text)
                    for text in [
                        "%{configs: [%{name: \"default\", plugins: [], requires: [ # none\n  ]}]}\n",
                        "%{configs: [\n  %{\n    requires: [\n      \"./checks/a.ex\"\n    ],\n    plugins: [{Acme, []}]\n  }\n]}\n",
                        "%{configs: [%{requires: checks}]}\n",
                        "# requires: [\"a.ex\"]\n%{configs: [%{name: \" requires: a\", files: %{excluded: [~r\"/a#b/\"]}, plugins: [Acme]}]}\n",
                        "%{requires: [Acme]}\n",
                    ]
                ],
                [[], ["plugins", "requires"], ["requires"], ["plugins"], ["requires"]],
            ),
            expect_equal(
                "a reference in a folder resolves from that folder",
                [normalized(value, "a/b") for value in ["../ruff.toml", "c.toml", "../../../up.toml"]],
                ["a/ruff.toml", "a/b/c.toml", None],
            ),
            expect_equal(
                "the root and each folder take the name the tool prefers among the files of the user",
                [
                    owned_root(configs["ruff"], ["a/.ruff.toml", "ruff.toml"]),
                    owned_root(configs["ruff"], ["a/ruff.toml"]),
                    owned_folders(configs["ruff"], ["a/ruff.toml", "a/.ruff.toml", "b/c/ruff.toml", "biome.json", "ruff.toml"]),
                ],
                ["ruff.toml", None, {"a": "a/.ruff.toml", "b/c": "b/c/ruff.toml"}],
            ),
            expect_equal(
                "a folder with both clippy names takes the one with the dot, as clippy does",
                owned_folders(CLIPPY_FILES, ["a/clippy.toml", "a/.clippy.toml", "b/c/clippy.toml", "clippy.toml"]),
                {"a": "a/.clippy.toml", "b/c": "b/c/clippy.toml"},
            ),
            expect_equal(
                "a file bound for every folder is not bound per folder",
                folder_files(_NESTED, ["lint/base.toml"]),
                {"a/b.toml": ["a", "c"], "a/ruff.toml": ["a"], "c/ruff.toml": ["c"]},
            ),
            expect_equal(
                "the packages of a JavaScript config are the bare imports without subpaths",
                imported_packages(_JS),
                ["@acme/eslint-plugin", "eslint", "eslint-plugin-vue"],
            ),
            expect_equal(
                "a config also gets the packages that its imports load and do not declare",
                with_companions(["eslint", "eslint-config-next"], {"eslint-config-next": ["next", "eslint"]}),
                ["eslint", "eslint-config-next", "next"],
            ),
            expect_equal(
                "a folder links a package that its package.json lists and its BUILD file links",
                [
                    links_package(package, manifest, build)
                    for package, manifest, build in [
                        ("one", _MANIFEST, "npm_link_all_packages(name = \"node_modules\")"),
                        ("@acme/two", _MANIFEST, "npm_link_package(name = \"node_modules/@acme/two\")"),
                        ("one", _MANIFEST, ""),
                        ("three", _MANIFEST, "npm_link_all_packages(name = \"node_modules\")"),
                        ("one", "{", "npm_link_all_packages(name = \"node_modules\")"),
                    ]
                ],
                [True, True, False, False, False],
            ),
            expect_equal(
                "a package binds for the folders whose configs import it, or for all when the root config does",
                package_folders(tool_binding("eslint.config.mjs", nested = _NESTED_PACKAGES, packages = ["@@//:node_modules/one"])),
                {"@@//:node_modules/one": [""], "@@//a:node_modules/@acme/two": ["a", "c"]},
            ),
            expect_equal(
                "a config binds through the target that wraps it, whatever its name",
                [config_target("dart_config", src, _WRAPPED) for src in ["analysis_options.yaml", "other.yaml", "ruff.toml", "missing.yaml"]],
                ["options", "other", "", ""],
            ),
            expect_equal(
                "references resolve from the workspace root and never leave it",
                [normalized(value) for value in ["./a//b/../c.toml", "a\\b.toml", "../up.toml", "/abs.toml", "C:/abs.toml", "."]],
                ["a/c.toml", "a/b.toml", None, None, None, None],
            ),
            expect_equal(
                "the BUILD file binds each config with what it references, and with an error for what it cannot",
                workspace_build(
                    {
                        "ruff": tool_binding("ruff.toml", ["lint/base.toml"], [], _NESTED),
                        "vale": tool_binding(".vale.ini", [], ["no \"styles\"", "no `more`"]),
                    },
                    {"families": {"python": {"lint": ["ruff"]}}},
                    "clippy.toml",
                    ["@b/.clippy.toml", "a/clippy.toml"],
                    {"": "1.15", "a": "1.22.3"},
                    ["inventory/license.toml"],
                ),
                _BUILD,
            ),
            expect_equal(
                "defs.bzl names the bound tools and the unused flags",
                [line for line in workspace_defs({"ruff": tool_binding("ruff.toml")}, ["tool_trivy", "tool_ty"]).splitlines() if line.startswith("CONFIG_TOOLS") or "tool_" in line],
                ["CONFIG_TOOLS = [\"ruff\"]", "    \"tool_trivy\",", "    \"tool_ty\","],
            ),
        ],
    )
