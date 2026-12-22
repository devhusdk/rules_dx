# Quality config design

This page fixes the rules for the lint and format configuration that dx ships. The shipped configs, the catalog audit and the overlap test cite it.

## One shipped config

- dx ships one config per tool, at `core/quality/configs/<tool>/config.<ext>`.
- The config lists each stable rule that is generally recommended long term, even when it makes code harder to write. It never enables a whole group or category. It leaves out style-only rules that the formatter or taste covers, preview and deprecated rules, all but one rule of each contradicting pair, and rules that depend on project input. Type checkers run in their strict modes.
- It also turns on guard rules: checks that catch code which silences or bypasses a check, such as a suppression without a reason.
- A config lists its rules explicitly and is self-contained.
- A config that disables a rule names the class of reason next to it: preview, deprecated, formatter conflict, contradicting pair or project input.
- Formatters run on tool defaults. A formatter knob stays only with a good reason: it is the generally recommended setting, it matches a linter or another formatter, or it fixes a cross-host bug. The config records the reason and its class next to the knob. A knob without a reason is dropped.
- Compiler warning sets and the `security.toml` and `license.toml` bases are fixed. A plain Bazel build matches dx.
- To change rules, the user points the tool at their own config: a native root file or a bound `dx_tool_config`.

## Gating

- Compiler warnings fail the build.
- Lint warnings fail the run through `--fail-on=warning`, the default.
- `@rules_dx//config:warnings_as_errors=false` or a target's `warnings_as_errors = False` is the only way to keep compiler warnings as warnings.

## Severity

- `error`: type errors, compile errors, security findings and certain bugs.
- `warning`: likely bugs, suspicious code, performance, maintainability and style (naming, readability, pedantic, codestyle).
- `info`: only what the tool itself labels a suggestion or hint, such as hlint `Suggestion`, staticcheck `QF` and vale `suggestion`.
- Severity is mapped once per tool, in its `tool()` row. A mapping never soft-disables a rule.

## Profiles

- Each tool has one base profile.
- A tool shared by several families uses the root profile.
- `dx.toml` is rejected when families that share a tool disagree about it.

## Rule IDs

- Tool rules are `tool/<native code>`.
- dx checks are `dx/<check>/<kind>`.
- Swapping the tool behind a language is a breaking change. `dx upgrade` flags it.

## Overlap

- Each concern has one owner per family.
- Each file type has one formatter. A linter that formats is that formatter.
- CI enforces both rules.

## Fixes

- `--apply` applies safe fixes only.
- `--unsafe` opts in to unsafe fixes. The mapping to each tool's own flag lives with the tool.

## Inclusion and levels

- The curated definitions and the catalog definitions each list rules with a level.
- A rule is removed from a shipped config when the tool deprecates it, moves it to preview, or it starts to conflict with the formatter or another enabled rule.
- A removed rule is deleted from the config file. It is not left disabled.

## Files

- A native root config file, when the user has one, wins.
- Otherwise dx writes the base config to `.dx/local/config/<tool>/base.*`.
- A user override is a copy of the base in the workspace root. On `dx upgrade` the copy is merged with the new base using a 3-way merge.
- `.dx/bazelrc` is committed. It holds the tool selection of `dx.toml` as `//config:families` entries, only where the selection differs from the defaults.
- `.dx/BUILD.bazel` exists, and is committed, only while the root has a tool config. `.dx/local/` is gitignored and holds the base configs and machine-local settings.

## Security scope and advisory data

- Static analysis and infrastructure-as-code checks are lint.
- Dependency, secret and image scans belong to `dx security`.
- SBOM is a report format, not a check.
- Advisory data is downloaded when `dx security` or `dx license` runs and cached for the day in `.dx/local/advisory/<date>/`.
