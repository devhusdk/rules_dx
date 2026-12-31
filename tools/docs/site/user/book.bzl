"""The curated user documentation book."""

load("//tools/docs/languages:pages.bzl", "LANGUAGE_TITLES")
load(":render.bzl", "mdbook_index", "mdbook_page", "mdbook_section")

visibility(["//docs", "//examples"])

BOOK_TITLE = "rules_dx"

BOOK_INTRO = """`rules_dx` gives you one `dx` command to build, test, lint, typecheck, format, generate, audit and release code in many languages. It runs on Bazel, a build tool that caches every step, and it fetches each language's toolchain for you.

## Choose your start

- **New project:** follow the [tutorial](docs/tutorial.md) from an empty directory to a passing `dx test`.
- **Repo that already uses Bazel:** [add dx to it](docs/adopting-existing-bazel.md), one package at a time.
- **Project without Bazel:** [move it to Bazel](docs/adopting-without-bazel.md) and keep your manifests and lock files.

The install commands in the tutorial are for Linux x86_64. On macOS or Windows, install `dx` with the [README quickstart](https://github.com/devhusdk/rules_dx#quickstart), then continue the tutorial at [Start a workspace](docs/tutorial.md#start-a-workspace). On Windows, also read [Set up Windows](docs/cli/commands/windows.md).

With `dx` installed, this command starts a new project in the directory `my-app`:

```sh
dx init --apply my-app
```

## Find a page

The `dx` tags of `MODULE.bazel` are on the [dx config](docs/cli/commands/config.md#modulebazel) page."""

def _doc(title, path, nested = False):
    return mdbook_page(title, "docs/" + path, "//docs:" + path, nested = nested)

def _command(title, page):
    return _doc(title, "cli/commands/" + page, nested = True)

USER_BOOK = [
    mdbook_index(BOOK_TITLE, BOOK_INTRO),
    mdbook_section("Start"),
    _doc("Tutorial", "tutorial.md"),
    _doc("Bazel for dx users", "bazel-for-dx-users.md"),
    _doc("Add dx to a Bazel repo", "adopting-existing-bazel.md"),
    _doc("Move a project to Bazel", "adopting-without-bazel.md"),
    _doc("Find a page by task", "README.md"),
    mdbook_section("Guides"),
    _doc("GitHub CI", "github-ci.md"),
    mdbook_page("Examples", "examples/README.md", "//examples:README.md"),
    mdbook_page("Docs CI", "examples/docs-ci/README.md", "//examples:docs-ci/README.md", nested = True),
    mdbook_page("GitLab CI", "examples/gitlab-ci/README.md", "//examples:gitlab-ci/README.md", nested = True),
    _doc("Use a remote cache", "remote-cache.md"),
    _doc("Use a proxy or custom CA", "proxy-and-ca.md"),
    _doc("Use private dependencies", "private-dependencies.md"),
    _doc("Set up your editor", "editors.md"),
    _doc("Use your own C/C++ toolchain", "own-cc-toolchain.md"),
    _doc("Set up Windows", "cli/commands/windows.md"),
    _doc("Run and test shell scripts", "shell.md"),
    _doc("Relax warnings and checks", "relaxing-checks.md"),
    _doc("Block lint suppressions", "ast-grep.md"),
    mdbook_section("Commands"),
    _doc("Overview", "cli/commands/README.md"),
    _command("dx add", "add.md"),
    _command("dx bench", "bench.md"),
    _command("dx build", "build.md"),
    _command("dx check", "check.md"),
    _command("dx clean", "clean.md"),
    _command("dx completion", "completion.md"),
    _command("dx config, MODULE.bazel", "config.md"),
    _command("dx coverage", "coverage.md"),
    _command("dx deploy", "deploy.md"),
    _command("dx docs", "docs.md"),
    _command("dx fetch", "fetch.md"),
    _command("dx fuzz", "fuzz.md"),
    _command("dx generate", "generate.md"),
    _command("dx init", "init.md"),
    _command("dx lint, typecheck, format", "quality.md"),
    _command("dx remove", "remove.md"),
    _command("dx run", "run.md"),
    _command("dx security, license", "audit.md"),
    _command("dx status", "status.md"),
    _command("dx sync", "sync.md"),
    _command("dx test", "test.md"),
    _command("dx update", "update.md"),
    _command("dx upgrade", "upgrade.md"),
    _command("dx watch", "watch.md"),
    _command("dx worktree", "worktree.md"),
    mdbook_section("Reference"),
    _doc("Settings", "settings.md"),
    _doc("Command flags", "command-flags.md"),
    _doc("Error codes", "error-codes.md"),
    _doc("Dependency sets", "cli/commands/dependency-sets.md"),
    _doc("Scope defaults", "cli/commands/scope-defaults.md"),
    _doc("Quality tools", "cli/commands/quality-tools.md"),
    _doc("Quality configs", "quality-configs.md"),
    _doc("Bazel preset", "bazel-preset.md"),
    _doc("Supported surface", "supported-surface.md"),
    mdbook_section("Languages"),
    _doc("Support matrix", "support-matrix.md"),
] + [
    _doc(title, "languages/%s.md" % lang, nested = True)
    for lang, title in LANGUAGE_TITLES.items()
]
