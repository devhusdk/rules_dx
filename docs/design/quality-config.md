# Quality config design

This page fixes the rules for the lint and format configuration that dx ships. The shipped configs, the catalog audit and the overlap test cite it.

## One shipped config

- dx ships one config per tool, at `core/quality/configs/<tool>/config.<ext>`.
- The config lists each stable rule that is generally recommended long term, even when it makes code harder to write. It never enables a whole group or category. It leaves out style-only rules that the formatter or taste covers, preview and deprecated rules, all but one rule of each contradicting pair, and rules that depend on project input. Type checkers run in their strict modes.
- It also turns on guard rules: checks that catch code which silences or bypasses a check, such as a suppression without a reason.
- A config lists its rules explicitly and is self-contained.
- A config that disables a rule gives the reason next to it, as a class and a sentence: preview, deprecated, formatter conflict, contradicting pair or project input. A line that disables several rules gives one reason per rule, by name.
- Where the format has no comments, or the rule is left out rather than disabled, `excluded.txt` next to the config records it as `<rule>: <class>, <reason>`.
- Formatters run on tool defaults. A formatter knob stays only with a good reason: it is the generally recommended setting, it matches a linter or another formatter, or it fixes a cross-host bug. The config records the reason and its class next to the knob. A knob without a reason is dropped.
- Compiler warning sets and the `security.toml` and `license.toml` bases are fixed. A plain Bazel build matches dx.
- To change rules, the user edits the root file, adds one in a subfolder, or binds a `dx_tool_config`.

## Gating

- Compiler warnings fail the build.
- Lint warnings fail the run through `--fail-on=warning`, the default.
- The compiler flags a target sets come after the shipped ones, so a target can turn off one warning in build, typecheck and lint.
- A target's `warnings_as_errors = False` keeps its compiler warnings as warnings in the build. Typecheck and lint still fail on them.

## Severity

- `error`: type errors, compile errors, security findings and certain bugs.
- `warning`: likely bugs, suspicious code, performance, maintainability and style (naming, readability, pedantic, codestyle).
- `info`: only what the tool itself labels a suggestion or hint, such as hlint `Suggestion`, staticcheck `QF` and vale `suggestion`.
- Severity is mapped once per tool, in its `tool()` row. A mapping never soft-disables a rule.

## Profiles

- Each tool has one base profile.
- A tool shared by several families uses the root profile.
- The tool choices are the tags of the `dx` module extension. Bazel and dx read them from one definition.

## Rule IDs

- Tool rules are `tool/<native code>`.
- dx checks are `dx/<check>/<kind>`.
- Swapping the tool behind a language is a breaking change. `dx upgrade` flags it.

## Overlap

- Two tools overlap when both write the same files for the same concern. A formatter always writes. A linter writes when it has fixes.
- A family never selects two tools that overlap. Linters that only check never overlap.
- CI enforces this.
- ESLint leaves the rules that Biome also reports to Biome in script files. It still runs them on Astro, MDX, Svelte and Vue files, which Biome does not lint. `core/quality/configs/eslint/overlap.txt` lists each rule that both keep, with what Biome misses.

## Fixes

- `--apply` applies safe fixes only.
- `--unsafe` opts in to unsafe fixes. The mapping to each tool's own flag lives with the tool.

## Inclusion and levels

- The curated definitions and the catalog definitions each list rules with a level.
- A rule is removed from a shipped config when the tool deprecates it, moves it to preview, or it starts to conflict with the formatter or another enabled rule.
- A removed rule is deleted from the config file. It is not left disabled.

## Files

- Config files live where the tool looks for them. Git ignores the ones the user has not changed. An edited one belongs to the user, who commits it.
- dx writes the shipped config to `.cache/dx/config/<tool>/base.*`. For vale it writes a styles folder, `.cache/dx/config/vale/styles`. Vale reads the files in its `.vale-config` before the root file.
- For a tool whose row in `core/quality/tool_defs.bzl` sets `extend_base`, dx writes a root file that extends the base. dx compares the file with the text it last wrote, in `.cache/dx/config/<tool>/root.*`, to notice an edit.
- `dx sync` links the npm packages the shipped ESLint config imports next to that base, only when a selected language runs eslint.
- For every other tool with a base, a user override is a copy of the base in the workspace root. On `dx upgrade` the copy is merged with the new base using a 3-way merge.
- The user's config replaces the shipped one, unless it extends the base.
- Bazel binds each file a config names, and the files those name. A name that dx can't read or find fails that tool. dx never skips it silently.
- A file that no config names, such as a detekt baseline or the ESLint suppressions, has its paths in the `beside` list of its tool. Bazel binds the first that exists and notices one you add later.
- `DX_CONFIGS` in `.dx/bazelrc` lists the configs the user owns. When a Go linter runs, it also lists every `go.mod`, for its Go version. Bazel reads no other config from the workspace, so an ignored file never changes a result. Where a config names the base, Bazel supplies its own copy. When the user owns no `biome.json`, Bazel makes a root one itself, because Biome matches the paths in a config from the folder of its root config.
- `.dx/bazelrc` is committed. `.cache/dx/` is gitignored and holds the base configs and machine-local settings.

## Schemas

- A schema is a local file. dx never downloads one that a file names.
- The library target of a file carries its schema, as in `toml_library`, `json_library` and `yaml_library`. No separate target binds the two.
- Gazelle fills in the schema from the schema line in the file.
- A schema that dx can't find is an error, never a file left unchecked.

## Generated types

A framework whose own command writes types is one `types_steps` entry in its `lang.json`: package, command, output directories, declaration files, source directories and config names. A command that writes inside the project names that directory in `from`, ambient types in `references`, files the framework rewrites in `written`, and `types_packages` when it installs missing `@types` packages itself. The build runs the project's locked package on declared inputs. Projects without the package get no targets. The output holds only declarations: sources it generates or imports are emitted as `.d.ts` with the project's `typescript`, so consumers never compile files outside their own `rootDir`.

## Security scope and advisory data

- Static analysis and infrastructure-as-code checks are lint.
- Dependency, secret and image scans belong to `dx security`.
- `dx security` checks every package list that `MODULE.bazel` uses. One that is missing, unreadable or stale is a failure.
- `dx security` itself names as not checked a list that `MODULE.bazel` doesn't use, and an ecosystem without advisories. They need no config entry and don't fail the run, but its result doesn't say clean.
- A package from Git or a URL fails the run until someone has reviewed it and an `[[exception]]` accepts it.
- SBOM is a report format, not a check.
- Cached advisory data is valid only while its source says it is unchanged. Never expire it by age or date.
- A source that cannot be reached fails the run. Only `--offline` reads the cache without asking.
- Verdicts are not cached.
