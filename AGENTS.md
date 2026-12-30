# Repository Instructions

This repository uses Bazel. Treat warnings as errors. Read `docs/AGENTS.md` before you edit docs.

## Layout

- Follow `docs/design/layout.md`. Root holds only language directories and the shared directories it lists. Never add a family module.
- Language code goes in `<lang>/`: public API only in `defs.bzl` and `extensions.bzl`, implementation in `private/`, tests in `tests/`. No label points into `private/`.
- `core/` never loads a language `.bzl` file. Pass the value in, or read it from `lang.json`.
- Every fact has one source. Language facts live in `<lang>/lang.json` and `<lang>/pins.json`; code derives languages, registries, owners and patches from them. Write only the exceptions to a default.
- Wire a new language or tool through its registry (`<lang>/lang.json`, `tool()` in `core/quality/tool_defs.bzl`). Code two families share goes in a shared crate or `.bzl` file, never a copy.
- Rules that choose what to build for take `platforms`, a string list. `target_compatible_with` only marks compatibility.
- Bazel flags every consumer needs go in the preset (`tools/bazelrc`), not in `.bazelrc`.

## Code

- No comments in any language, Rust `///`/`//!` and Go doc comments included. Use names and tests instead.
- Kept: tool directives, shebangs, license headers, lines tools parse (`# Why:`, `# Upstream:`, `# dx:`, `# floor:`), `LCOV_EXCL_*`, `// SAFETY:`, one Starlark docstring line per item, one clap `--help` line per flag. Assigned strings like `_HUB_BUILD = """..."""` are code.
- No suppressions. No `#[allow]`, `#[expect]`, `noqa`, `buildifier: disable`, `shellcheck disable`, `eslint-disable`, or lint excludes. Fix the cause.
- Use a normal `<name>_library`, `<name>_binary` or `<name>_test` target. Add a home-made kind only where no normal rule fits.
- No `# keep` in BUILD files, and no `# gazelle:` line for something Gazelle can work out: fix the Gazelle extension. Where it can't, such as an ambiguity or a name no lock gives, add the line in the narrowest package.
- Every action stays cacheable. No `no-cache`, `no-remote`, `--nocache_test_results`, `--noremote_accept_cached` or `modify_execution_info`. If a result depends on the host, make the host fact an input.
- Generate files at build time. If one must be checked in, a freshness test regenerates and diffs it. Generated data holds only non-default keys.
- Nothing is released, so write no compatibility code: no deprecated attr, in-module `alias`, re-export `.bzl` file, or version conditional.
- Delete dead code, unused modes and flags, and empty allowlists.
- "Not there" and "could not read" are different results. Only the first may have a default.

## Tests

- Never assume one platform behaves like another. Where behavior can differ (paths, links, file modes, processes, sandboxing, tool binaries), prove it on each platform, or name the ones you did not run.
- Test behavior, not text. No grep, regex or `contains` over source, BUILD, workflow or `MODULE.bazel` text, and no guards that code lacks something. Read structured data or run the thing.
- No tests that restate constants, pins, tables or defaults, and no literal-count asserts. Size limits are ceilings, never exact counts.
- Never assume a tool or our own code behaves the same on another platform. Every platform that is claimed is tested, and no check is restricted to save time. A restriction that stays has its reason next to it: `not_on` on a matrix case, `unsupported` on a tool row, a `# Why:` line elsewhere. `//tools/ci/restrictions:restrictions_test` fails on a BUILD or `.bzl` restriction without one.
- Tests are fast and deterministic: write under `TEST_TMPDIR`, seed randomness, and use no host tools, wall-clock asserts or sleeps. No test uses the network, except the two kinds in `docs/design/tests.md`.
- Never hide a failure with a longer timeout, a retry, `flaky`, or a skip. Fix it.
- Goldens only for user-facing message text. One table-driven test, not near-copies. Shared helpers go in `dx_testing` (`tools/testing`) or `dx_test_scratch` (`cli/test_scratch`).
- Refresh a golden with `bazel test --test_env=UPDATE_EXPECT=1 <target>`, then review the diff. `dx_testing::update_expect` is the only switch.

## Upstream and patches

- Don't wait on upstream. Patch it here, or fetch the fixed rule set in rules_dx's own module extension. Then open an upstream issue and a small PR with a regression test that follows that repo's contributing guide. Link both from the rules_dx issue.
- Bazel bugs get fixed in Bazel, never worked around with retries, sleeps, restarts, flag downgrades or tags. Put the fix on the `devhusdk/bazel` fork, cut `<version>-dxN`, and move `.bazelversion` to it.
- A fix that belongs upstream is a patch in `patches/`, never rules_dx code. Only code that doesn't belong upstream goes in rules_dx itself.
- Patch whatever is needed. Every patch's `Upstream:` line names the upstream issue or PR; `held (<owner>/<repo>)` for a fix not posted upstream yet; `none` only for a rules_dx-only change. Delete the patch once the pinned release has the fix.

## Workflow

- Fresh clone or container: run `dx --version` first. It builds dx from source.
- Never pass `--announce_rc`. It prints the remote cache key.
- CI: every check has one owning job. Reuse `.github/actions/`. No multi-line bash in workflows; call a tested script.
- CI never runs for a pull request: only `main` is checked, after the merge.
- Run the tests you think matter most for your change on your own machine, then merge. Don't run everything first, and don't start a workflow to test a pull request.
  - Run `dx check` on the changed files. Then merge with `tools/ci/merge.sh <pull request number>` on the pull request's branch, and never with `gh api` or the button. It merges `origin/main` in, stops if a changed file is not formatted, names the files no target owns (check those yourself), pushes, and squash-merges that head.
  - On a conflict, merge `origin/main` and test again.
- Use GitHub runners only for prebuilt publishes and for what needs Windows. Run Linux tests on your own machine.
- After a Rust change, run `bazel test --config=clippy_all_hosts --build_tests_only --test_tag_filters=dx-clippy-all-hosts <packages>`. It compiles the code for Linux, macOS and Windows, so a `cfg` mistake shows before the merge.
- After a change under `gazelle/`, run `dx generate --apply` at the root and commit the BUILD files it rewrites.
- A reported failure may be fixed already: run it on a freshly fetched `origin/main` first.
- Run a test that may take over 10 minutes in the background. A foreground shell cuts it off.

<!-- dx:begin -->

- Start: in a checkout only you use (a cloud session, a container, your tool's own worktree), work there. In a shared one, run `dx worktree add <branch>`, work in the slot it prints, then `dx worktree release`.
- Fix first: `dx check --apply <paths>`.
- Then verify: `dx test <paths>`.
- Before a PR: `dx check <paths>`. Where CI does not run dx, your `dx check` and `dx test` runs are the only gate.
- One file: `dx test <file>`.
- One test: `dx test <label> -- --test_filter=<name>`.
- Read the `--output=json` result.
- Lint config: edit the tool's own root file; for tools without extends, run `dx config override <tool>`; never edit `.dx/` (generated, drift-checked).

<!-- dx:end -->
