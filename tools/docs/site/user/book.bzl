"""The curated user documentation book."""

load("//tools/docs/languages:pages.bzl", "LANGUAGE_TITLES")
load(":render.bzl", "mdbook_index", "mdbook_page", "mdbook_section")

visibility(["//docs", "//examples"])

BOOK_TITLE = "rules_dx"

BOOK_INTRO = (
    "`rules_dx` is a Bazel developer platform with one `dx` CLI for build, test, " +
    "lint, typecheck, format, generate, audit, and release tasks. " +
    "Install Bazel via Bazelisk, then run `dx` through Bazel:"
)

INDEX_LINK_LIST = "```sh" + "\n" + "bazel run @rules_dx//dx/launch:dx -- --help" + "\n" + "```"

USER_BOOK = [
    mdbook_index(BOOK_TITLE, BOOK_INTRO + "\n\n" + INDEX_LINK_LIST),
    mdbook_section("Quickstart"),
    mdbook_page("Documentation", "docs/README.md", "//docs:README.md"),
    mdbook_page(
        "Adopting rules_dx In An Existing Bazel Repo",
        "docs/adopting-existing-bazel.md",
        "//docs:adopting-existing-bazel.md",
    ),
    mdbook_page(
        "Adopting rules_dx Without Bazel Experience",
        "docs/adopting-without-bazel.md",
        "//docs:adopting-without-bazel.md",
    ),
    mdbook_page("Tutorial", "docs/tutorial.md", "//docs:tutorial.md"),
    mdbook_page("Bazel For dx Users", "docs/bazel-for-dx-users.md", "//docs:bazel-for-dx-users.md"),
    mdbook_page("Proxy And CA Certificates", "docs/proxy-and-ca.md", "//docs:proxy-and-ca.md"),
    mdbook_page("Use A Remote Cache", "docs/remote-cache.md", "//docs:remote-cache.md"),
    mdbook_page("Use Your Own C/C++ Toolchain", "docs/own-cc-toolchain.md", "//docs:own-cc-toolchain.md"),
    mdbook_page("Use JetBrains IDEs And Other Editors", "docs/editors.md", "//docs:editors.md"),
    mdbook_section("Command Reference"),
    mdbook_page(
        "Command Reference",
        "docs/cli/commands/README.md",
        "//docs:cli/commands/README.md",
    ),
    mdbook_page("Command Flags", "docs/command-flags.md", "//docs:command-flags.md"),
    mdbook_page("Error Codes", "docs/error-codes.md", "//docs:error-codes.md"),
    mdbook_page(
        "Build, Test, Coverage, Run",
        "docs/cli/commands/build-test-coverage.md",
        "//docs:cli/commands/build-test-coverage.md",
    ),
    mdbook_page("Deploy", "docs/cli/commands/deploy.md", "//docs:cli/commands/deploy.md"),
    mdbook_page(
        "Quality",
        "docs/cli/commands/quality.md",
        "//docs:cli/commands/quality.md",
    ),
    mdbook_page("Check", "docs/cli/commands/check.md", "//docs:cli/commands/check.md"),
    mdbook_page(
        "Clean",
        "docs/cli/commands/clean.md",
        "//docs:cli/commands/clean.md",
    ),
    mdbook_page("Lock", "docs/cli/commands/lock.md", "//docs:cli/commands/lock.md"),
    mdbook_page("Fetch", "docs/cli/commands/fetch.md", "//docs:cli/commands/fetch.md"),
    mdbook_page(
        "Generate",
        "docs/cli/commands/generate.md",
        "//docs:cli/commands/generate.md",
    ),
    mdbook_page("Docs", "docs/cli/commands/docs.md", "//docs:cli/commands/docs.md"),
    mdbook_page(
        "Audit, Update",
        "docs/cli/commands/audit-update.md",
        "//docs:cli/commands/audit-update.md",
    ),
    mdbook_page(
        "Config Reference",
        "docs/cli/commands/config.md",
        "//docs:cli/commands/config.md",
    ),
    mdbook_page(
        "Sync",
        "docs/cli/commands/sync.md",
        "//docs:cli/commands/sync.md",
    ),
    mdbook_page("Init", "docs/cli/commands/init.md", "//docs:cli/commands/init.md"),
    mdbook_page("Bazel Preset", "docs/bazel-preset.md", "//docs:bazel-preset.md"),
    mdbook_page("Upgrade", "docs/cli/commands/upgrade.md", "//docs:cli/commands/upgrade.md"),
    mdbook_page("Bench", "docs/cli/commands/bench.md", "//docs:cli/commands/bench.md"),
    mdbook_page("Fuzz", "docs/cli/commands/fuzz.md", "//docs:cli/commands/fuzz.md"),
    mdbook_page(
        "Offline Bundle",
        "docs/cli/commands/offline-bundle.md",
        "//docs:cli/commands/offline-bundle.md",
    ),
    mdbook_page(
        "Status",
        "docs/cli/commands/status.md",
        "//docs:cli/commands/status.md",
    ),
    mdbook_page("Watch", "docs/cli/commands/watch.md", "//docs:cli/commands/watch.md"),
    mdbook_page("Windows", "docs/cli/commands/windows.md", "//docs:cli/commands/windows.md"),
    mdbook_page("Worktree", "docs/cli/commands/worktree.md", "//docs:cli/commands/worktree.md"),
    mdbook_page(
        "Completion",
        "docs/cli/commands/completion.md",
        "//docs:cli/commands/completion.md",
    ),
    mdbook_page("Explain", "docs/cli/commands/explain.md", "//docs:cli/commands/explain.md"),
    mdbook_page(
        "Scope Defaults",
        "docs/cli/commands/scope-defaults.md",
        "//docs:cli/commands/scope-defaults.md",
    ),
    mdbook_section("CI"),
    mdbook_page("GitHub CI", "docs/github-ci.md", "//docs:github-ci.md"),
    mdbook_section("Support"),
    mdbook_page("Support Matrix", "docs/support-matrix.md", "//docs:support-matrix.md"),
    mdbook_page("Supported Surface", "docs/supported-surface.md", "//docs:supported-surface.md"),
    mdbook_page("Quality Configs", "docs/quality-configs.md", "//docs:quality-configs.md"),
    mdbook_page("Block Lint Suppression Comments", "docs/ast-grep.md", "//docs:ast-grep.md"),
    mdbook_section("Languages"),
] + [
    mdbook_page(title, "docs/languages/%s.md" % lang, "//docs:languages/%s.md" % lang)
    for lang, title in LANGUAGE_TITLES.items()
] + [
    mdbook_section("Examples"),
    mdbook_page("Examples", "examples/README.md", "//examples:README.md"),
    mdbook_page("Docs CI", "examples/docs-ci/README.md", "//examples:docs-ci/README.md"),
    mdbook_page(
        "GitLab CI",
        "examples/gitlab-ci/README.md",
        "//examples:gitlab-ci/README.md",
    ),
]
