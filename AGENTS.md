# Repository Instructions

This repository uses Bazel.

- Treat warnings as errors.
- Docs rules also live in `docs/AGENTS.md`. Read it before you edit docs.
- Repo layout rules live in `docs/design/layout.md`. New language code goes in `<lang>/`. Never add a family module. Build-rule changes for `php`, `lua` and `qt` go in the `rules_php`, `rules_lua` and `rules_qt` rule-set modules.
- Public API only in `<lang>/defs.bzl` and `<lang>/extensions.bzl`. Implementation goes in `<lang>/private/`. Tests go in `<lang>/tests/`. No label points into `private/`.
- Every fact has one source; language facts live in `<lang>/lang.json` and `<lang>/pins.json`. Code reads it and derives lists of languages, registries, owners and patches from it. Never repeat its values or keep a copy by hand. Write only the exceptions to a default.
- Generate files at build time. If one must be checked in, a freshness test regenerates and diffs it; never sync it by hand. Generated data holds only non-default keys.
- `core/` never loads a language `.bzl` file. One exception: `core/quality/tools.bzl` loads the `_tools.bzl` files.
- Root holds only language directories and the shared directories in `docs/design/layout.md`.
- Docs are for people who use or release rules_dx: command pages, guides, tutorials, the generated `docs/support-matrix.md`, READMEs, `examples/`, and runbooks like `RELEASING.md`. Never write design rationale, history, alternatives, or implementation notes. One exception: the "What rules_dx replaces" section in `README.md` may state what you get and what it costs. Keep it to those two lists.
- User docs stay complete: every command page documents its flags, scopes, output, reports, exit codes, and examples. Match `dx <command> --help`. Keep them user-facing; still no rationale, history, or issue numbers.
- No comments in any language, Rust `///`/`//!` and Go doc comments included. Use names and tests instead. Assigned strings like `_HUB_BUILD = """..."""` are code, not comments.
- Kept: tool directives, shebangs, license headers, lines tools parse (`# Why:`, `# Upstream:`, `# dx:`), `LCOV_EXCL_*`, `# floor:`, `// SAFETY:`, one Starlark docstring line per item, one clap `--help` line per flag.
- Nothing is released, so write no compatibility code: no deprecated attr, in-module `alias`, re-export `.bzl` file, version conditional, or name that says so.
- Delete dead code, unused modes and flags, and empty allowlists. Don't keep them for later.
- Wire a new language or tool through its registry (`<lang>/lang.json`, `tool()` in `core/quality/tool_defs.bzl`), not by hand edits in many files. Code two families share goes in a shared crate or `.bzl` file, never a copy.
- Test behavior, not text. No grep, regex or `contains` over source, BUILD, workflow or `MODULE.bazel` text, no source-scanning allowlists, no guards that code lacks something. Read structured data or run the thing.
- No tests that restate constants, pins, tables or defaults, and no literal-count asserts. Size limits are ceilings or ratchets, never exact counts.
- Tests are deterministic: write under `TEST_TMPDIR`, seed all randomness, and use no network, no host tools like `ldd` or browsers, no wall-clock asserts, and no sleeps to wait for something.
- Use goldens only for user-facing message text; assert outcomes otherwise. Write one table-driven test, not near-copies, and none for a behavior another test already covers. Shared test helpers go in `dx_testing` (`tools/testing`) or `dx_test_scratch` (`cli/test_scratch`).
- CI: every check has one owning job. Run on Linux unless the check depends on the host. Reuse `.github/actions/`. No multi-line bash in workflows; call a tested script.
- Rules that choose what to build for take `platforms`, a string list; `target_compatible_with` only marks compatibility.
- Write plain and human, like you are showing a colleague. Short sentences, everyday words, commands first. In docs, one line on what a thing does and when to use it is welcome. Leave out design backstory, except the "What rules_dx replaces" section in `README.md`.
- Don't wait on upstream. Patch it here, or fetch the fixed rule set in rules_dx's own module extension, so consumers get the fix now. Then fix it upstream too: open an upstream issue first, then a small PR that follows that repo's contributing guide and style and includes a regression test. Link both from the rules_dx issue.
- Bazel bugs get fixed in Bazel, not worked around in rules_dx. No retries, sleeps, restarts, flag downgrades, or tags that hide a Bazel bug. Open a bazelbuild/bazel issue and a PR with a regression test. Put the fix on the `devhusdk/bazel` fork branch, cut a new fork build (`<version>-dxN`), and move `.bazelversion` to it. Delete the fork patch once an upstream release carries the fix.
- Patches only shrink. Every patch's `Upstream:` line names the upstream issue or pull request; `none` only for a rules_dx-only change. Bump to a release with the fix instead of patching, and delete the patch once the pinned release carries it.
- No `actions: write`? Comment `/evidence platforms=["macos_arm64"] task=test scope=//pkg/...` on the issue or PR. It dispatches `evidence.yml` and replies with the run URL. Wait with `gh pr checks <n> --watch`.
- Changed a lock input (`MODULE.bazel`, a `bazel_dep`, a `.bzl` file, a patch, `.bazelversion`, a `pins.json`)? `tools/dx check --apply --affected` refreshes the root `MODULE.bazel.lock`; commit it in the same PR. Every extension keeps one `general` lock entry. CI runs `tools/dx run //tools/testing:locks -- --check` after the merge (push to main, nightly) and fails on a diff; PRs only enforce `--lockfile_mode=error`. A lock merge conflict resolves itself when the two sides edit different entries; otherwise run `tools/dx check --apply --affected`.
- Fresh container or clone: run `tools/dx --version` first. It fetches Bazelisk when `bazel` is missing and builds dx. See "Work in a cloud container" in CONTRIBUTING.md.

<!-- dx:begin -->
- Start: `tools/dx worktree add <branch>`. Finish: `tools/dx worktree release`. Work in the slot it prints, not in the main checkout.
- Fix first: `tools/dx check --apply --affected`.
- Then verify: `tools/dx test --affected`.
- Before a PR: `tools/dx check --affected`. It is the gate.
- One file: `tools/dx test <file>`.
- One test: `tools/dx test <label> -- --test_filter=<name>`.
- Read the `--output=json` result.
- Lint config: edit the tool's own root file; for tools without extends, run `tools/dx config override <tool>`; the tier is `tier` in dx.toml; never edit `.dx/` (generated, drift-checked).
<!-- dx:end -->
