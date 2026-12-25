"""Quality tool rows for the js family."""

load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "biome",
        adapters = {
            "format": ["javascript", "json", "jsonc", "jsx", "typescript", "tsx"],
            "lint": ["javascript", "json", "jsonc", "jsx", "typescript", "tsx"],
        },
        config = config(
            suffixes = [".json", ".jsonc"],
            files = ["biome.json", "biome.jsonc", ".biome.json", ".biome.jsonc"],
            ext = "json",
            extend_base = "{\n\t\"extends\": [\"./{base}\"]\n}\n",
            root_key = "root",
            stage_native = True,
            ships_config = True,
            suppressions = ["biome-ignore"],
            suppression_extensions = [".cjs", ".css", ".cts", ".js", ".json", ".jsonc", ".jsx", ".mjs", ".mts", ".ts", ".tsx"],
            references = ["json:extends"],
            rule_keys = ["linter.rules"],
        ),
        severity = severity(categories = {
            "lint/a11y": "warning",
            "lint/complexity": "warning",
            "lint/correctness": "error",
            "lint/performance": "warning",
            "lint/security": "error",
            "lint/style": "warning",
            "lint/suspicious": "warning",
        }, floor = "info"),
        support = [
            row(
                capability = "format",
                classes = ["javascript", "jsx"],
                family = "javascript",
                fix = "supported",
            ),
            row(
                capability = "lint",
                classes = ["javascript", "jsx"],
                family = "javascript",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["tsx", "typescript"],
                family = "typescript",
                fix = "supported",
            ),
            row(
                capability = "lint",
                classes = ["tsx", "typescript"],
                family = "typescript",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["json", "jsonc"],
                family = "json",
                fix = "supported",
            ),
            row(
                capability = "lint",
                classes = ["json", "jsonc"],
                family = "json",
                fix = "supported",
            ),
        ],
        unsafe_fixes = True,
    ),
    tool(
        id = "eslint",
        adapters = {"lint": ["astro", "javascript", "jsx", "mdx", "svelte", "tsx", "typescript", "vue"]},
        config = config(
            suffixes = [".js", ".mjs", ".cjs"],
            files = [
                "eslint.config.js",
                "eslint.config.mjs",
                "eslint.config.cjs",
                "eslint.config.ts",
                "eslint.config.mts",
                "eslint.config.cts",
                ".eslintrc*",
            ],
            ext = "mjs",
            extend_base = "import base from \"./{base}\";\n\nexport default [...base];\n",
            references = ["js"],
            comment = "//",
            init_order = 2,
            family = "js",
            ships_config = True,
            suppressions = ["eslint-disable"],
            suppression_extensions = [".astro", ".cjs", ".cts", ".js", ".jsx", ".mjs", ".mts", ".svelte", ".ts", ".tsx", ".vue"],
        ),
        severity = severity(default = "warning", categories = {"security/": "error"}),
        support = [
            row(
                capability = "lint",
                classes = ["javascript"],
                family = "javascript",
                fix = "check_only",
            ),
            row(
                capability = "lint",
                classes = ["tsx", "typescript"],
                family = "typescript",
                fix = "check_only",
            ),
            row(
                capability = "lint",
                classes = ["astro"],
                family = "astro",
                fix = "check_only",
            ),
            row(
                capability = "lint",
                classes = ["svelte"],
                family = "svelte",
                fix = "check_only",
            ),
            row(
                capability = "lint",
                classes = ["vue"],
                family = "vue",
                fix = "check_only",
            ),
            row(
                capability = "lint",
                classes = ["mdx"],
                family = "mdx",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "remark",
        adapters = {"format": ["mdx"]},
        config = config(suffixes = [".json"], ships_config = True, binds_base = False),
        support = [
            row(
                capability = "format",
                classes = ["mdx"],
                family = "mdx",
                fix = "supported",
            ),
        ],
    ),
    tool(
        id = "stylelint",
        adapters = {"lint": ["css", "less", "scss"]},
        config = config(
            suffixes = [".json"],
            files = [".stylelintrc.json", ".stylelintrc*", "stylelint.config.*"],
            ext = "json",
            init_order = 4,
            extensions = [".css"],
            ships_config = True,
            suppressions = ["stylelint-disable"],
            suppression_extensions = [".css", ".less", ".scss"],
        ),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["css", "less", "scss"],
                family = "css",
                fix = "check_only",
                platforms = ["linux_x86_64"],
            ),
        ],
    ),
    tool(
        id = "tsc",
        adapters = {
            "typecheck": ["astro", "javascript", "jsx", "mdx", "svelte", "tsx", "typescript", "vue"],
        },
        config = config(
            files = ["tsconfig.json"],
            ext = "json",
            comment = "//",
            config_dir = "tsconfig",
            init_order = 3,
            family = "js",
            ships_config = True,
            binds_base = False,
        ),
        severity = severity(default = "error"),
    ),
]
