"""Quality tool rows for the core family."""

load("//core/quality:taxonomy.bzl", "TAXONOMY")
load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

visibility(["//tools/..."])

_TYPOS_EXCLUDED_FAMILIES = ["core", "cue", "json", "jupyter", "oci_image"]

_TYPOS_EXCLUDED_CLASSES = ["api_spec_ref"]

_AST_GREP_FAMILIES = ["css", "javascript", "json", "python", "ruby", "typescript"]

_TYPOS_FAMILY_CLASSES = {
    family: [class_id for class_id in classes if class_id not in _TYPOS_EXCLUDED_CLASSES]
    for family, classes in TAXONOMY.items()
    if family not in _TYPOS_EXCLUDED_FAMILIES
}

TOOLS = [
    tool(
        id = "actionlint",
        adapters = {"lint": ["github_workflow"]},
        config = config(kind = "none", ships_config = True),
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
        id = "asciidoctor",
        adapters = {"lint": ["asciidoc"]},
        config = config(kind = "none", ships_config = True),
        support = [
            row(
                capability = "lint",
                classes = ["asciidoc"],
                family = "asciidoc",
                fix = "check_only",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "ast_grep",
        adapters = {"lint": sorted([c for family in _AST_GREP_FAMILIES for c in TAXONOMY[family]])},
        concerns = {"lint": "suppression"},
        config = config(
            suffixes = [".yml"],
            ext = "yml",
            comment = "#",
            ships_config = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = TAXONOMY[family],
                family = family,
                fix = "check_only",
            )
            for family in _AST_GREP_FAMILIES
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
            ),
            row(
                capability = "typecheck",
                classes = ["avro"],
                family = "avro",
                fix = "check_only",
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
            ships_config = True,
        ),
        severity = severity(default = "error"),
        support = [
            row(
                capability = "format",
                classes = ["protobuf"],
                family = "protobuf",
                fix = "supported",
                transport = "single",
            ),
            row(
                capability = "lint",
                classes = ["protobuf"],
                family = "protobuf",
                fix = "check_only",
            ),
            row(
                capability = "typecheck",
                classes = ["protobuf"],
                family = "protobuf",
                fix = "check_only",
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
            ships_config = True,
            stage_native = True,
        ),
        severity = severity(default = "error"),
        support = [
            row(
                capability = "lint",
                classes = ["starlark"],
                family = "starlark",
                fix = "check_only",
            ),
            row(
                capability = "format",
                classes = ["starlark"],
                family = "starlark",
                fix = "supported",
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
            ),
            row(
                capability = "typecheck",
                classes = ["capnp"],
                family = "capnp",
                fix = "check_only",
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
            ),
            row(
                capability = "typecheck",
                classes = ["flatbuffers"],
                family = "flatbuffers",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "gplint",
        adapters = {"lint": ["gherkin"]},
        config = config(suffixes = [".gplintrc", ".json"], ships_config = True),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["gherkin"],
                family = "gherkin",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "graphql_eslint",
        adapters = {
            "lint": ["graphql"],
            "typecheck": ["graphql"],
        },
        config = config(suffixes = [".json"], ships_config = True),
        support = [
            row(
                capability = "lint",
                classes = ["graphql"],
                family = "graphql",
                fix = "check_only",
            ),
            row(
                capability = "typecheck",
                classes = ["graphql"],
                family = "graphql",
                fix = "check_only",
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
            ships_config = True,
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
        config = config(suffixes = [".txt"], ships_config = True),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["markdown"],
                family = "markdown",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "prettier",
        adapters = {
            "format": ["api_spec", "api_spec_ref", "astro", "avro", "cloudformation", "css", "dockerfile", "gherkin", "graphql", "helm", "html", "json5", "less", "markdown", "php", "scss", "svelte", "vue", "xml"],
        },
        config = config(suffixes = [".prettierrc", ".json", ".json5", ".yaml", ".yml", ".toml", ".mjs", ".cjs", ".js"], ships_config = True, binds_base = False),
        support = [
            row(
                capability = "format",
                classes = ["api_spec", "api_spec_ref"],
                family = "api_spec",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["dockerfile"],
                family = "dockerfile",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["php"],
                family = "php",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["xml"],
                family = "xml",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["gherkin"],
                family = "gherkin",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["avro"],
                family = "avro",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["cloudformation"],
                family = "cloudformation",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["markdown"],
                family = "markdown",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["helm"],
                family = "helm",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["astro"],
                family = "astro",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["css", "less", "scss"],
                family = "css",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["graphql"],
                family = "graphql",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["html"],
                family = "html",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["json5"],
                family = "json",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["svelte"],
                family = "svelte",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["vue"],
                family = "vue",
                fix = "supported",
            ),
        ],
    ),
    tool(
        id = "qmlformat",
        adapters = {"format": ["qml"]},
        config = config(suffixes = [".qmlformat.ini"], ships_config = True),
        support = [
            row(
                capability = "format",
                classes = ["qml"],
                family = "qml",
                fix = "supported",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "qmllint",
        adapters = {
            "lint": ["qml"],
            "typecheck": ["qml"],
        },
        config = config(suffixes = [".qmllint.ini"], ships_config = True),
        support = [
            row(
                capability = "lint",
                classes = ["qml"],
                family = "qml",
                fix = "check_only",
            ),
            row(
                capability = "typecheck",
                classes = ["qml"],
                family = "qml",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "redocly",
        adapters = {"lint": ["api_spec"]},
        config = config(suffixes = [".yaml", ".yml"], ships_config = True, config_source = "redocly spec and an explicit rule list"),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["api_spec"],
                family = "api_spec",
                fix = "check_only",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "schema_check",
        adapters = {"typecheck": ["ansible", "api_spec", "api_spec_ref", "cloudformation", "github_workflow", "helm", "json", "jsonc", "kubernetes", "toml", "yaml"]},
        support = [
            row(
                capability = "typecheck",
                classes = classes,
                family = family,
                fix = "check_only",
            )
            for family, classes in [
                ("ansible", ["ansible"]),
                ("api_spec", ["api_spec", "api_spec_ref"]),
                ("cloudformation", ["cloudformation"]),
                ("core", ["github_workflow"]),
                ("helm", ["helm"]),
                ("json", ["json", "jsonc"]),
                ("kubernetes", ["kubernetes"]),
                ("toml", ["toml"]),
                ("yaml", ["yaml"]),
            ]
        ],
    ),
    tool(
        id = "taplo",
        adapters = {
            "format": ["toml"],
            "lint": ["toml"],
        },
        config = config(
            suffixes = [".toml"],
            files = [".taplo.toml"],
            ext = "toml",
            ships_config = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = ["toml"],
                family = "toml",
                fix = "check_only",
            ),
            row(
                capability = "format",
                classes = ["toml"],
                family = "toml",
                fix = "supported",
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
            ),
            row(
                capability = "typecheck",
                classes = ["thrift"],
                family = "thrift",
                fix = "check_only",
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
            ships_config = True,
            stage_native = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = ["toml"],
                family = "toml",
                fix = "check_only",
            ),
            row(
                capability = "format",
                classes = ["toml"],
                family = "toml",
                fix = "supported",
            ),
        ],
    ),
    tool(
        id = "trivy_config",
        adapters = {"lint": ["bicep", "cloudformation", "dockerfile", "helm", "kubernetes", "terraform"]},
        concerns = {"lint": "security"},
        config = config(suffixes = [".txt"], ships_config = True),
        support = [
            row(
                capability = "lint",
                classes = ["bicep"],
                family = "bicep",
                fix = "check_only",
                transport = "single",
            ),
            row(
                capability = "lint",
                classes = ["cloudformation"],
                family = "cloudformation",
                fix = "check_only",
                transport = "single",
            ),
            row(
                capability = "lint",
                classes = ["dockerfile"],
                family = "dockerfile",
                fix = "check_only",
                transport = "single",
            ),
            row(
                capability = "lint",
                classes = ["helm"],
                family = "helm",
                fix = "check_only",
                transport = "single",
            ),
            row(
                capability = "lint",
                classes = ["kubernetes"],
                family = "kubernetes",
                fix = "check_only",
                transport = "single",
            ),
            row(
                capability = "lint",
                classes = ["terraform"],
                family = "terraform",
                fix = "check_only",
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
            ships_config = True,
            lists_findings = True,
        ),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = classes,
                family = family,
                fix = "supported",
                state = "qualified" if family == "text" else "supported",
            )
            for family, classes in sorted(_TYPOS_FAMILY_CLASSES.items())
        ],
    ),
    tool(
        id = "zizmor",
        adapters = {"lint": ["github_workflow"]},
        concerns = {"lint": "security"},
        config = config(suffixes = [".txt"], ships_config = True),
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
