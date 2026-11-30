"""Quality tool rows for the core family."""

load("//core/quality:taxonomy.bzl", "TAXONOMY")
load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

visibility(["//tools/..."])

# Families and classes typos does not spell check; every other taxonomy class is checked.
_TYPOS_EXCLUDED_FAMILIES = ["core", "cue", "json", "jupyter", "oci_image"]

_TYPOS_EXCLUDED_CLASSES = ["api_spec_ref"]

_TYPOS_FAMILY_CLASSES = {
    family: [class_id for class_id in entry.classes if class_id not in _TYPOS_EXCLUDED_CLASSES]
    for family, entry in TAXONOMY.items()
    if family not in _TYPOS_EXCLUDED_FAMILIES
}

TOOLS = [
    tool(
        id = "actionlint",
        adapters = {"lint": ["github_workflow"]},
        config = config(kind = "none", tier_active = True),
        support = [
            row(
                capability = "lint",
                classes = ["github_workflow"],
                family = "core",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "avro_tools",
        adapters = {
            "lint": ["avro"],
            "typecheck": ["avro"],
        },
        support = [
            row(
                capability = "lint",
                classes = ["avro"],
                family = "avro",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "typecheck",
                classes = ["avro"],
                family = "avro",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
        ],
    ),
    tool(
        id = "buf",
        adapters = {
            "format": ["protobuf"],
            "lint": ["protobuf"],
            "typecheck": ["protobuf"],
        },
        config = config(
            suffixes = [".yaml"],
            files = ["buf.yaml"],
            ext = "yaml",
            tier_active = True,
        ),
        severity = severity(default = "warning", categories = {"COMPILE": "error"}),
        support = [
            row(
                capability = "format",
                classes = ["protobuf"],
                family = "protobuf",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
                transport = "single",
            ),
            row(
                capability = "lint",
                classes = ["protobuf"],
                family = "protobuf",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "typecheck",
                classes = ["protobuf"],
                family = "protobuf",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
        ],
    ),
    tool(
        id = "buildifier",
        adapters = {
            "format": ["starlark"],
            "lint": ["starlark"],
        },
        config = config(
            suffixes = [".json"],
            files = [".buildifier.json"],
            ext = "json",
            tier_active = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = ["starlark"],
                family = "starlark",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "format",
                classes = ["starlark"],
                family = "starlark",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
        ],
    ),
    tool(
        id = "capnp",
        adapters = {
            "lint": ["capnp"],
            "typecheck": ["capnp"],
        },
        support = [
            row(
                capability = "lint",
                classes = ["capnp"],
                family = "capnp",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "typecheck",
                classes = ["capnp"],
                family = "capnp",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
        ],
    ),
    tool(
        id = "flatc",
        adapters = {
            "lint": ["flatbuffers"],
            "typecheck": ["flatbuffers"],
        },
        support = [
            row(
                capability = "lint",
                classes = ["flatbuffers"],
                family = "flatbuffers",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "typecheck",
                classes = ["flatbuffers"],
                family = "flatbuffers",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
        ],
    ),
    tool(
        id = "gplint",
        adapters = {"lint": ["gherkin"]},
        config = config(suffixes = [".gplintrc", ".json"], tier_active = True),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["gherkin"],
                family = "gherkin",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
        ],
    ),
    tool(
        id = "graphql_eslint",
        adapters = {
            "lint": ["graphql"],
            "typecheck": ["graphql"],
        },
        config = config(suffixes = [".json"], tier_active = True),
        support = [
            row(
                capability = "lint",
                classes = ["graphql"],
                family = "graphql",
                fix = "check_only",
                platforms = ["linux_x86_64"],
            ),
            row(
                capability = "typecheck",
                classes = ["graphql"],
                family = "graphql",
                fix = "check_only",
                platforms = ["linux_x86_64"],
            ),
        ],
    ),
    tool(
        id = "lychee",
        adapters = {"lint": ["asciidoc", "html", "markdown", "mdx", "rst"]},
        concerns = {"lint": "links"},
        config = config(
            suffixes = [".toml"],
            files = ["lychee.toml"],
            ext = "toml",
            comment = "#",
            tier_active = True,
        ),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["asciidoc"],
                family = "asciidoc",
                fix = "check_only",
            ),
            row(
                capability = "lint",
                classes = ["html"],
                family = "html",
                fix = "check_only",
            ),
            row(
                capability = "lint",
                classes = ["markdown"],
                family = "markdown",
                fix = "check_only",
            ),
            row(
                capability = "lint",
                classes = ["mdx"],
                family = "mdx",
                fix = "check_only",
            ),
            row(
                capability = "lint",
                classes = ["rst"],
                family = "rst",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "markdown_check",
        adapters = {"lint": ["markdown"]},
        config = config(suffixes = [".txt"], tier_active = True),
        severity = severity(default = "warning"),
    ),
    tool(
        id = "prettier",
        adapters = {
            "format": ["api_spec", "api_spec_ref", "astro", "avro", "cloudformation", "css", "dockerfile", "gherkin", "graphql", "helm", "html", "json5", "less", "markdown", "php", "scss", "svelte", "vue", "xml"],
        },
        config = config(suffixes = [".prettierrc", ".json", ".json5", ".yaml", ".yml", ".toml", ".mjs", ".cjs", ".js"], tier_active = True, tier_base = False),
        support = [
            row(
                capability = "format",
                classes = ["api_spec", "api_spec_ref"],
                family = "api_spec",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "format",
                classes = ["dockerfile"],
                family = "dockerfile",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "format",
                classes = ["php"],
                family = "php",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "format",
                classes = ["xml"],
                family = "xml",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "format",
                classes = ["gherkin"],
                family = "gherkin",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "format",
                classes = ["avro"],
                family = "avro",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "format",
                classes = ["cloudformation"],
                family = "cloudformation",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "format",
                classes = ["markdown"],
                family = "markdown",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "format",
                classes = ["helm"],
                family = "helm",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
        ],
    ),
    tool(
        id = "qmlformat",
        adapters = {"format": ["qml"]},
        config = config(suffixes = [".qmlformat.ini"], tier_active = True),
        support = [
            row(
                capability = "format",
                classes = ["qml"],
                family = "qml",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "qmllint",
        severity = severity(floor = "warning"),
        adapters = {
            "lint": ["qml"],
            "typecheck": ["qml"],
        },
        config = config(suffixes = [".qmllint.ini"], tier_active = True),
        support = [
            row(
                capability = "lint",
                classes = ["qml"],
                family = "qml",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "typecheck",
                classes = ["qml"],
                family = "qml",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
        ],
    ),
    tool(
        id = "redocly",
        adapters = {"lint": ["api_spec"]},
        config = config(suffixes = [".yaml", ".yml"], tier_active = True, tier_source = "redocly spec and all rulesets"),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["api_spec"],
                family = "api_spec",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "taplo",
        adapters = {
            "format": ["toml"],
            "lint": ["toml"],
            "typecheck": ["toml"],
        },
        config = config(
            suffixes = [".toml"],
            files = [".taplo.toml"],
            ext = "toml",
            tier_active = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = ["toml"],
                family = "toml",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "typecheck",
                classes = ["toml"],
                family = "toml",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "format",
                classes = ["toml"],
                family = "toml",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
        ],
    ),
    tool(
        id = "thrift",
        adapters = {
            "lint": ["thrift"],
            "typecheck": ["thrift"],
        },
        support = [
            row(
                capability = "lint",
                classes = ["thrift"],
                family = "thrift",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "typecheck",
                classes = ["thrift"],
                family = "thrift",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
        ],
    ),
    tool(
        id = "tombi",
        adapters = {
            "format": ["toml"],
            "lint": ["toml"],
        },
        config = config(
            suffixes = [".toml"],
            files = ["tombi.toml"],
            ext = "toml",
            tier_active = True,
            stage_native = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = ["toml"],
                family = "toml",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
            row(
                capability = "format",
                classes = ["toml"],
                family = "toml",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
            ),
        ],
    ),
    tool(
        id = "trivy_config",
        severity = severity(floor = "warning"),
        adapters = {"lint": ["bicep", "cloudformation", "helm", "kubernetes", "terraform"]},
        concerns = {"lint": "security"},
        config = config(suffixes = [".txt"], tier_active = True),
        support = [
            row(
                capability = "lint",
                classes = ["bicep"],
                family = "bicep",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
                transport = "single",
            ),
            row(
                capability = "lint",
                classes = ["cloudformation"],
                family = "cloudformation",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
                transport = "single",
            ),
            row(
                capability = "lint",
                classes = ["helm"],
                family = "helm",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
                transport = "single",
            ),
            row(
                capability = "lint",
                classes = ["kubernetes"],
                family = "kubernetes",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
                transport = "single",
            ),
            row(
                capability = "lint",
                classes = ["terraform"],
                family = "terraform",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "typos",
        adapters = {"lint": sorted([c for classes in _TYPOS_FAMILY_CLASSES.values() for c in classes])},
        concerns = {"lint": "spelling"},
        config = config(
            suffixes = [".toml"],
            files = ["typos.toml"],
            ext = "toml",
            comment = "#",
            tier_active = True,
        ),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = classes,
                family = family,
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"],
                state = "qualified" if family == "text" else "supported",
            )
            for family, classes in sorted(_TYPOS_FAMILY_CLASSES.items())
        ],
    ),
    tool(
        id = "zizmor",
        severity = severity(floor = "warning"),
        adapters = {"lint": ["github_workflow"]},
        concerns = {"lint": "security"},
        config = config(suffixes = [".txt"], tier_active = True),
        support = [
            row(
                capability = "lint",
                classes = ["github_workflow"],
                family = "core",
                fix = "check_only",
                transport = "single",
            ),
        ],
    ),
]
