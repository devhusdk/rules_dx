"""Quality tool rows for the core family."""

load("//core/quality:taxonomy.bzl", "TAXONOMY")
load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "NO_MARKERS", "config", "ignore", "markers", "own_guard", "row", "severity", "tool", "unguarded")

visibility(["//tools/..."])

_TYPOS_FIXED_FAMILIES = ["asciidoc", "markdown", "rst", "text"]

_AST_GREP_CLASSES = {
    family: TAXONOMY[family]
    for family in [
        "ansible",
        "astro",
        "bicep",
        "cc",
        "cloudformation",
        "cmake",
        "csharp",
        "css",
        "cuda",
        "d",
        "dockerfile",
        "elixir",
        "erlang",
        "fortran",
        "fsharp",
        "graphql",
        "haskell",
        "helm",
        "html_template",
        "java",
        "javascript",
        "jupyter",
        "kotlin",
        "kubernetes",
        "latex",
        "lua",
        "mdx",
        "nix",
        "objc",
        "ocaml",
        "php",
        "pkl",
        "python",
        "qml",
        "rego",
        "ruby",
        "scala",
        "shell",
        "starlark",
        "svelte",
        "swift",
        "terraform",
        "toml",
        "typescript",
        "vue",
        "yaml",
    ]
} | {"core": ["github_workflow"], "json": ["json", "jsonc"]}

# Why: an image is a tar of layers, so it has no text to spell check.
_TYPOS_FAMILY_CLASSES = {
    family: classes
    for family, classes in TAXONOMY.items()
    if family != "oci_image"
}

TOOLS = [
    tool(
        id = "actionlint",
        suppressions = NO_MARKERS,
        adapters = {"lint": ["github_workflow"]},
        config = config(
            suffixes = [".yaml", ".yml"],
            files = [".github/actionlint.yaml", ".github/actionlint.yml"],
            ships_config = True,
            binds_base = False,
        ),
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
        suppressions = NO_MARKERS,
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
        suppressions = NO_MARKERS,
        adapters = {"lint": sorted([class_id for classes in _AST_GREP_CLASSES.values() for class_id in classes])},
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
                classes = classes,
                family = family,
                fix = "check_only",
            )
            for family, classes in _AST_GREP_CLASSES.items()
        ],
    ),
    tool(
        id = "avro_tools",
        suppressions = NO_MARKERS,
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
        suppressions = own_guard("disallow_comment_ignores"),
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
        suppressions = markers([
            ignore(
                ["buildifier: disable", "buildozer: disable"],
                [".bazel", ".bzl", ".star", "BUILD", "WORKSPACE"],
                pattern = "(?i)(?P<reason>[^#\\n]*?)(?P<marker>build(ifier|ozer): disable)",
                reason = "=[\\w-]+(\\s*,\\s*[\\w-]+)*\\s*$",
                template = "# {reason} buildifier: disable={rules}",
            ),
        ]),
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
                fix = "supported",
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
        suppressions = NO_MARKERS,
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
        suppressions = NO_MARKERS,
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
        suppressions = NO_MARKERS,
        adapters = {"lint": ["gherkin"]},
        config = config(
            suffixes = [".gplintrc", ".json"],
            files = [".gplintrc"],
            ext = "json",
            ships_config = True,
            nearest = True,
        ),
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
        suppressions = markers([
            ignore(
                ["eslint-disable"],
                [".gql", ".graphql"],
                pattern = "eslint-disable-next-line",
                reason = "(-next-line|-line)?\\s+[@\\w](?s:.*?)\\s-{2,}\\s",
                template = "# eslint-disable-next-line {rules} -- {reason}",
            ),
            ignore(
                ["eslint-disable"],
                [".gql", ".graphql"],
                pattern = "eslint-disable-line",
                reason = "(-next-line|-line)?\\s+[@\\w](?s:.*?)\\s-{2,}\\s",
                template = "# eslint-disable-line {rules} -- {reason}",
            ),
            ignore(
                ["eslint-disable"],
                [".gql", ".graphql"],
                pattern = "eslint-disable",
                reason = "(-next-line|-line)?\\s+[@\\w](?s:.*?)\\s-{2,}\\s",
                template = "# eslint-disable {rules} -- {reason}",
            ),
        ]),
        adapters = {
            "lint": ["graphql"],
            "typecheck": ["graphql"],
        },
        config = config(suffixes = [".json"], ships_config = True),
        severity = severity(categories = {"not-checked": "info"}),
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
        suppressions = NO_MARKERS,
        adapters = {"lint": ["asciidoc", "html", "markdown", "mdx", "rst"]},
        concerns = {"lint": "links"},
        config = config(
            suffixes = [".toml"],
            files = ["lychee.toml"],
            ext = "toml",
            comment = "#",
            ships_config = True,
            nearest = True,
        ),
        severity = severity(default = "warning", categories = {"no-site-root": "info"}),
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
        suppressions = NO_MARKERS,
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
        suppressions = unguarded(["prettier-ignore"], LAYOUT_ONLY),
        adapters = {
            "format": ["api_spec", "api_spec_ref", "astro", "avro", "cloudformation", "css", "dockerfile", "gherkin", "graphql", "helm", "html", "json5", "less", "markdown", "php", "scss", "svelte", "vue", "xml"],
        },
        config = config(
            suffixes = [".prettierrc", ".json", ".json5", ".yaml", ".yml", ".toml", ".mjs", ".cjs", ".js"],
            files = [".prettierrc", ".prettierrc.json", ".prettierrc.yml", ".prettierrc.yaml", ".prettierrc.json5", ".prettierrc.toml"],
            ext = "json",
            ships_config = True,
            nearest = True,
            binds_base = False,
            unread = [".prettierrc.js", ".prettierrc.mjs", ".prettierrc.cjs", ".prettierrc.ts", ".prettierrc.mts", ".prettierrc.cts", "prettier.config.js", "prettier.config.mjs", "prettier.config.cjs", "prettier.config.ts", "prettier.config.mts", "prettier.config.cts"],
        ),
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
        suppressions = NO_MARKERS,
        adapters = {"format": ["qml"]},
        config = config(
            suffixes = [".qmlformat.ini"],
            files = [".qmlformat.ini"],
            ext = "qmlformat.ini",
            comment = ";",
            ships_config = True,
            nearest = True,
        ),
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
        suppressions = markers([ignore(["qmllint disable"], [".qml"], reason = "(?:[ \\t]+[\\w.-]+)+\\s*$", template = "// {reason}\n// qmllint disable {rules}", beside = "above")]),
        adapters = {
            "lint": ["qml"],
            "typecheck": ["qml"],
        },
        config = config(
            suffixes = [".qmllint.ini"],
            files = [".qmllint.ini"],
            ext = "qmllint.ini",
            comment = ";",
            ships_config = True,
            nearest = True,
        ),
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
        suppressions = NO_MARKERS,
        adapters = {"lint": ["api_spec"]},
        config = config(
            suffixes = [".yaml", ".yml"],
            files = ["redocly.yaml"],
            beside = [".redocly.lint-ignore.yaml"],
            ext = "yaml",
            ships_config = True,
            nearest = True,
            config_source = "redocly spec and an explicit rule list",
        ),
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
        suppressions = NO_MARKERS,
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
        suppressions = NO_MARKERS,
        adapters = {
            "format": ["toml"],
            "lint": ["toml"],
        },
        config = config(
            suffixes = [".toml"],
            files = [".taplo.toml", "taplo.toml"],
            ext = "toml",
            ships_config = True,
            nearest = True,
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
                collides_with = "tombi",
                family = "toml",
                fix = "supported",
            ),
        ],
    ),
    tool(
        id = "thrift",
        suppressions = NO_MARKERS,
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
        suppressions = markers([
            ignore(
                ["#:tombi lint"],
                [".toml"],
                pattern = "^#:tombi\\s*(\"lint\"|'lint'|lint)",
                reason = "([^#\"'\\n]|\"[^\"\\n]*\"|'[^'\\n]*')*#",
                template = "#:tombi lint.disabled = true # {reason}",
            ),
            ignore(
                ["tombi: lint"],
                [".toml"],
                pattern = "#\\s*tombi:\\s*(\"lint\"|'lint'|lint)",
                reason = "[^#\\n]*?\\brules\\b([^#\"'\\n]|\"[^\"\\n]*\"|'[^'\\n]*')*#",
                template = "# tombi: lint.rules.{rules}.disabled = true # {reason}",
            ),
        ]),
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
        suppressions = markers([
            ignore(
                ["tfsec:ignore"],
                [".containerfile", ".dockerfile", ".template", ".tf", ".tfvars", ".yaml", ".yml", "Containerfile", "Dockerfile"],
                pattern = "tfsec:ignore:",
                reason = "\\w\\S*\\s",
                template = "# tfsec:ignore:{rules} {reason}",
            ),
            ignore(
                ["trivy:ignore"],
                [".containerfile", ".dockerfile", ".template", ".tf", ".tfvars", ".yaml", ".yml", "Containerfile", "Dockerfile"],
                pattern = "trivy:ignore:",
                reason = "\\w\\S*\\s",
                template = "# trivy:ignore:{rules} {reason}",
            ),
            ignore(["tfsec:ignore", "trivy:ignore"], [".bicep", ".bicepparam"]),
        ]),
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
        suppressions = NO_MARKERS,
        adapters = {"lint": sorted([c for classes in _TYPOS_FAMILY_CLASSES.values() for c in classes])},
        concerns = {"lint": "spelling"},
        config = config(
            suffixes = [".toml"],
            files = ["typos.toml", "_typos.toml", ".typos.toml"],
            ext = "toml",
            comment = "#",
            ships_config = True,
            lists_findings = True,
            nearest = True,
        ),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = classes,
                family = family,
                fix = "supported" if family in _TYPOS_FIXED_FAMILIES else "check_only",
                state = "qualified" if family == "text" else "supported",
            )
            for family, classes in sorted(_TYPOS_FAMILY_CLASSES.items())
        ],
    ),
    tool(
        id = "zizmor",
        suppressions = markers([
            ignore(
                ["zizmor: ignore"],
                [".yaml", ".yml"],
                pattern = "zizmor: ignore",
                reason = "\\[[^\\]]*\\]\\s",
                template = "# zizmor: ignore[{rules}] {reason}",
            ),
        ]),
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
