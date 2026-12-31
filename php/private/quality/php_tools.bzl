"""Quality tool rows for the php family."""

load("//core/quality:tool_defs.bzl", "config", "ignore", "markers", "own_guard", "row", "severity", "tool")

visibility(["//tools/quality"])

PHPSTAN_EXTENSIONS = {
    name: "vendor/phpstan/%s/" % name
    for name in ["phpstan-deprecation-rules", "phpstan-strict-rules"]
}

TOOLS = [
    tool(
        id = "phpcs",
        suppressions = markers([
            ignore(
                ["phpcs:ignoreFile"],
                [".php"],
                pattern = "(?i)phpcs:ignoreFile",
                reason = "\\s+--",
                template = "// phpcs:ignoreFile -- {reason}",
            ),
            ignore(
                ["phpcs:ignore"],
                [".php"],
                pattern = "(?i)phpcs:ignore",
                reason = "(File\\s+|\\s+\\w(?s:.*?)\\s)--",
                template = "// phpcs:ignore {rules} -- {reason}",
            ),
            ignore(
                ["phpcs:disable"],
                [".php"],
                pattern = "(?i)phpcs:disable",
                reason = "\\s+\\w(?s:.*?)\\s--",
                template = "// phpcs:disable {rules} -- {reason}",
            ),
        ]),
        adapters = {"lint": ["php"]},
        config = config(
            suffixes = [".xml", ".xml.dist"],
            files = [".phpcs.xml", "phpcs.xml", ".phpcs.xml.dist", "phpcs.xml.dist"],
            ext = "xml",
            references = ["phpcs"],
            sets_layout = "php",
            refused = {"phpcs": "dx has only the sniffs of PHP_CodeSniffer and the ones that a rule of this file names"},
            ships_config = True,
            nearest = True,
        ),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["php"],
                family = "php",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "phpstan",
        suppressions = own_guard("reportIgnoresWithoutComments", template = "// @phpstan-ignore {rule} ({reason})", place = "line_above", never = ["phpstan.parse"]),
        adapters = {
            "typecheck": ["php"],
        },
        config = config(
            suffixes = [".neon", ".neon.dist"],
            files = [".phpstan.neon", "phpstan.neon", ".phpstan.neon.dist", "phpstan.neon.dist", ".phpstan.dist.neon", "phpstan.dist.neon"],
            ext = "neon",
            comment = "#",
            references = ["neon:includes", "neon:parameters.bootstrapFiles", "neon:parameters.scanFiles", "neon:parameters.stubFiles"],
            provided = PHPSTAN_EXTENSIONS.values() + ["phar://phpstan.phar/"],
            ships_config = True,
            config_source = "phpstan level 0 plus an explicit rule list from level 1 to max, phpstan-strict-rules and phpstan-deprecation-rules",
        ),
        severity = severity(default = "error"),
        support = [
            row(
                capability = "typecheck",
                classes = ["php"],
                context = "target_coupled",
                family = "php",
                fix = "check_only",
            ),
        ],
    ),
]
