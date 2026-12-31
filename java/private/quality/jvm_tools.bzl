"""Quality tool rows for the jvm family."""

load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "NO_MARKERS", "config", "ignore", "markers", "own_guard", "row", "severity", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "detekt",
        suppressions = own_guard("kotlinc_suppression"),
        adapters = {"lint": ["kotlin"]},
        config = config(
            suffixes = [".yml", ".yaml"],
            files = ["config/detekt/detekt.yml", "detekt.yml"],
            beside = ["detekt-baseline.xml", "config/detekt/baseline.xml"],
            ext = "yml",
            comment = "#",
            ships_config = True,
        ),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["kotlin"],
                family = "kotlin",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "google_java_format",
        suppressions = NO_MARKERS,
        adapters = {"format": ["java"]},
        support = [
            row(
                capability = "format",
                classes = ["java"],
                family = "java",
                fix = "supported",
            ),
        ],
    ),
    tool(
        id = "javac",
        suppressions = markers([
            ignore(["@SuppressWarnings"], [".java"], reason = "\\(\\s*(?:value\\s*=\\s*)?\\{?\\s*[\"\\w]", template = "// {reason}\n@SuppressWarnings(\"{rules}\")", beside = "around"),
            ignore(["@SuppressWarnings"], [".java"], pattern = "^@([A-Za-z_.]+[.])?SuppressWarnings[^)]*\"(?i:all|PMD)\""),
        ]),
        severity = severity(default = "error"),
        adapters = {"typecheck": ["java"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["java"],
                context = "target_coupled",
                family = "java",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "kotlinc",
        suppressions = markers([
            ignore(["@Suppress", "@file:Suppress"], [".kt", ".kts"], reason = "\\(\\s*(?:names\\s*=\\s*\\[\\s*)?[\"\\w]", template = "// {reason}\n@Suppress(\"{rules}\")", beside = "around"),
            ignore(["@Suppress", "@file:Suppress"], [".kt", ".kts"], pattern = "^@(file:)?([A-Za-z_.]+[.])?Suppress[^)]*\"(?i:(?:detekt[.:])?all|detekt)\""),
        ]),
        severity = severity(default = "error"),
        adapters = {"typecheck": ["kotlin"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["kotlin"],
                context = "target_coupled",
                family = "kotlin",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "ktfmt",
        suppressions = NO_MARKERS,
        adapters = {"format": ["kotlin"]},
        config = config(kind = "none", ships_config = True),
        support = [
            row(
                capability = "format",
                classes = ["kotlin"],
                family = "kotlin",
                fix = "supported",
            ),
        ],
    ),
    tool(
        id = "pmd",
        suppressions = markers([
            ignore(
                ["NOPMD"],
                [".java"],
                reason = "\\s*",
                template = "// NOPMD - {reason}",
            ),
        ]),
        adapters = {"lint": ["java"]},
        config = config(suffixes = [".xml"], ships_config = True),
        severity = severity(
            default = "warning",
            categories = {
                "HardCodedCryptoKey": "error",
                "InsecureCryptoIv": "error",
            },
        ),
        support = [
            row(
                capability = "lint",
                classes = ["java"],
                family = "java",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "scalac",
        suppressions = markers([
            ignore(["@nowarn"], [".sc", ".scala"], reason = "\\(\\s*(?:value\\s*=\\s*)?\"+[^\"]+\"", template = "// {reason}\n@nowarn(\"cat={rules}\")", beside = "around"),
            ignore(["@SuppressWarnings"], [".sc", ".scala"], reason = "\\(\\s*(?:value\\s*=\\s*)?Array\\(\\s*[\"\\w]", template = "// {reason}\n@SuppressWarnings(Array(\"{rules}\"))", beside = "around"),
            ignore(["@SuppressWarnings"], [".sc", ".scala"], pattern = "^@([A-Za-z_.]+[.])?SuppressWarnings[^)]*\"(?i:all)\""),
        ]),
        severity = severity(default = "error"),
        adapters = {"typecheck": ["scala"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["scala"],
                context = "target_coupled",
                family = "scala",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "scalafix",
        suppressions = markers([
            ignore(
                ["scalafix:off"],
                [".sc", ".scala"],
                reason = "\\s+\\w[^;\\n]*;",
                template = "// scalafix:off {rules}; {reason}",
            ),
            ignore(
                ["scalafix:ok"],
                [".sc", ".scala"],
                reason = "\\s+\\w[^;\\n]*;",
                template = "// scalafix:ok {rules}; {reason}",
            ),
        ]),
        adapters = {"lint": ["scala"]},
        config = config(
            suffixes = [".conf"],
            files = [".scalafix.conf"],
            ext = "conf",
            comment = "#",
            ships_config = True,
            refused = {"hocon": "dx reads only this file and has only the rules that scalafix contains"},
            nearest = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = ["scala"],
                context = "target_coupled",
                family = "scala",
                fix = "supported",
            ),
        ],
    ),
    tool(
        id = "scalafmt",
        suppressions = unguarded(["format: off"], LAYOUT_ONLY),
        adapters = {"format": ["scala"]},
        config = config(suffixes = [".conf"], files = [".scalafmt.conf"], ships_config = True),
        support = [
            row(
                capability = "format",
                classes = ["scala"],
                family = "scala",
                fix = "supported",
            ),
        ],
    ),
    tool(
        id = "spotbugs",
        suppressions = markers([
            ignore(
                ["@SuppressFBWarnings"],
                [".java"],
                reason = "(?s:.*?)\\b(value\\s*=(?s:.*?)\\bjustification\\s*=\\s*(?P<reason>\"[^\"]*\"|[\\w.]+)|justification\\s*=\\s*(\"[^\"]*\\pL[^\"]*\"|[\\w.]+)(\\s*,\\s*\\w+\\s*=\\s*(\"[^\"]*\"|\\{[^}]*\\}|[\\w.]+))*?\\s*,\\s*value\\s*=)",
                template = "@SuppressFBWarnings(value = \"{rules}\", justification = \"{reason}\")",
            ),
        ]),
        adapters = {"lint": ["java"]},
        concerns = {"lint": "bytecode"},
        config = config(suffixes = [".xml"], ships_config = True),
        severity = severity(
            default = "warning",
            categories = {
                "ASE_": "error",
                "DMI_CONSTANT_DB_PASSWORD": "error",
                "DMI_EMPTY_DB_PASSWORD": "error",
                "HRS_": "error",
                "PT_": "error",
                "UNS_": "error",
                "USBC_": "error",
                "USO_": "error",
                "XSS_": "error",
            },
        ),
        support = [
            row(
                capability = "lint",
                classes = ["java"],
                context = "target_coupled",
                family = "java",
                fix = "check_only",
            ),
        ],
    ),
]
