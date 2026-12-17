# Scope defaults

Use this page to see which targets a dx command runs on when you name none, and how to narrow it.

A scope tells a command what to work on. It is a Bazel label such as `//cli:dx`, a pattern such as `//cli/...` for every target under `cli/`, a file or directory, or one of the `--here` and `--affected` flags. A target is one buildable unit, such as a library, a binary or a test.

```sh
dx lint --here
dx build //cli/...
dx test //pkg/...
dx check --affected --output=json
```

## Defaults by command

| Command | No scope means |
| --- | --- |
| `build`, `test`, `coverage`, `fetch`, `bench`, `fuzz`, `lint`, `typecheck`, `format`, `check`, `security`, `license` | `//...`. Pass `--affected` for only what your changes reach. |
| `generate` | The whole repo. |
| `docs` | The docs sites, shards, and API trees under `//...`. |
| `update` | Every set. Or pass `set`, `set:package`, a label, or a path. `<set:package> <version>` takes one package and one version. |
| `run` | A runnable scope. With none, dx runs the only executable target in the repo, or lists up to 10 to pick from. |
| `deploy` | Exactly one main-workspace label. |
| `watch` | A watchable command plus its scopes. |
| `init` | An optional directory. |
| `completion` | Exactly one shell. |
| `clean`, `status`, `upgrade`, `worktree` | No scopes. |

## Scope shapes

- Labels and patterns: `//...`, `//pkg:target`. Only `dx run` accepts `@repo//...`.
- Files and directories: workspace-relative paths. A file resolves to the rules in the workspace that use it. To find them, dx loads only the workspace's own packages and fetches only the repos their `BUILD` files load from. A file that a `.bazelrc` flag names, or one that reaches such a target, resolves to its owning targets only, and dx prints a `next:` line to run `dx check --affected` to re-check everything that reads it. A directory becomes `//dir/...`. Paths with control characters are refused.
- `--here`: the current directory tree, as `//path/...` (`//...` at the root). Under `bazel run` it uses `BUILD_WORKING_DIRECTORY`. It does not combine with scopes. Accepted by `build`, `test`, `coverage`, `fetch`, `bench`, `fuzz`, `lint`, `typecheck`, `format`, `generate`, `check`, `security`, `license`, and `docs`.
- `--affected`: the targets your changes reach. `format` and the format phase of `check` use only the targets that read a changed file. `lint` and the lint phase of `check` add the targets that depend on those directly. `generate` and the generate phase of `check` use the directories of the changed files, without the packages below them and without the directories `.bazelignore` or a `# gazelle:exclude` directive leaves out, except a lock set's directory. With `--apply`, `format`, `lint`, `typecheck`, and the other phases of `check` write only the changed files and the `BUILD` file of each one's package. A `MODULE.bazel.lock` change that only rewrites the `bzlTransitiveDigest` or `usagesDigest` of a module extension selects nothing. It does not combine with `--here`. With scopes, `build`, `test`, `coverage`, `fetch`, `lint`, `typecheck`, `format`, and `check` keep only the affected targets inside them, so `dx test --affected //svc/...` runs the affected tests under `//svc`; `generate`, `security`, and `license` reject scopes with it. Accepted by `build`, `test`, `coverage`, `fetch`, `lint`, `typecheck`, `format`, `generate`, `check`, `security`, and `license`. `docs` rejects it.

Targets that do not fit the target platform are skipped by `build`, `test`, `coverage`, `lint`, `typecheck`, `format`, and `check`. Skipped tests report `skipped`. Pass `-- --noskip_incompatible_explicit_targets` to fail on them. `dx run` fails on them.

## `--affected`

`--affected` is for CI pull request jobs, for example `dx check --affected`. Locally, run without it and pass the paths you changed.

Changes are the files whose content differs from the baseline: the tree of the last run of the same command, flags and scopes on this host. dx reads no Git history. The baseline also records the external repos Bazel defines (`bazel mod show_repo --all_repos`), so a `MODULE.bazel` or lock change selects the users of the repos that changed. A user of a repo is a target that depends on one of its labels, directly or through other external repos, or is an instance of a rule the repo defines. A target that reaches a changed file only through an external repo whose rules depend on your targets, such as a repo a module extension writes, is selected too. Every run saves its tree as the next baseline, whatever its exit code; `--plan-only` saves nothing. A run that does not exit `0` also saves the targets it did not see pass: tests without a passing final result, targets that failed to build or have an error finding, and every target of a phase that did not finish. The next `--affected` run selects those targets as well as the changed ones, while they still exist, with the reason `not verified by the run that saved the baseline`. A target leaves the list only when a run sees it pass. A `check --coverage` run also saves its baseline as the baseline of the same `check` without `--coverage`. Baselines are kept in `.dx/local/affected_baseline`. Files under `.bazelignore` directories count, except `node_modules`. In a subdirectory workspace, changes outside it are ignored, except a `local_path_override` path.

The first run, a run with no baseline, and a run where dx cannot read the tree or the repos, run everything: `whole_repo` is true and the reason names why.

A workspace has a Bazel wrapper when `tools/bazel` exists, or the directory `BAZELISK_WRAPPER_DIRECTORY` names in the environment or in the `.bazeliskrc` of the workspace or home directory holds `bazel`. dx also finds platform-suffixed wrappers, such as `bazel.linux-x86_64` or `bazel.x86_64`, and on Windows `bazel.exe`, `bazel.ps1` and `bazel.bat`. In such a workspace, dx first runs each Bazel command the run uses through the wrapper without building, such as `bazel test --nobuild`, and keeps a digest of the options Bazel reports, never the options themselves. `check` runs `bazel run`, `bazel build` and `bazel test`, `deploy` runs `bazel build` and `bazel run`, and `generate` runs `bazel run`. `--coverage` adds `bazel coverage`. The digest covers the Bazel version, the startup options, the command options and the Starlark flags. It leaves out the startup options dx passes, the output locations, the flags left out of the remote key and the environment, except the variables that `--action_env`, `--repo_env` and `--test_env` pass through. When a digest differs from the baseline, or is missing from it, the plan selects every target. dx probes the rule graph query the same way and keys the cached rule graph by its digest. During the run, dx reads the options Bazel reports for each `build`, `test`, `coverage`, `run` and `fetch`. When the wrapper added, dropped or changed other options or startup options than it did for the probe, or Bazel reports none, dx prints `dx: affected: the Bazel wrapper passed options the plan did not probe; the next --affected run covers every target`. A run that did not select every target then exits 1, and the next run selects every target. Every argument dx passed and every argument the wrapper added must appear as given in the command line Bazel reports, including Starlark flags at their default values, flag aliases, targets and the arguments after `--`. dx passes `--experimental_run_bep_event_include_residue` to each `bazel run`, so its build event file and any `--bes_backend` receive the arguments after `--`. When the rule graph query differs from its probe the same way, dx keeps neither its graph nor any other query cache for the rest of the run. The `dx sync` that follows a run with `--affected` starts after the plan, so it does not count as a run of the plan. `bazel vendor` reports no options, so `fetch --vendor` always selects every target in such a workspace.

Each changed file maps to the targets that use it as an input, then to their reverse dependencies in `//...`: the targets that depend on them. Every phase leaves out targets tagged `manual`, as `//...` does, unless you name the target on the command line. Their non-`manual` dependents stay selected. A file no target uses, such as a README that no `srcs` or `glob` names, selects nothing. A new file that a `glob` picks up selects the target that uses the glob.

- `format` and the format phase of `check` keep only the targets that read a changed file: the rules that own it, the rules that use a `filegroup` or `genrule` that owns it or a file such a rule generates, and the rules that take one of those, or an `alias` of one, as `crate`, `upstream`, `beam`, `dx_tfm_variants`, or `aspect_hints`, such as a Rust test of a library.
- `lint` and the lint phase of `check` keep those targets plus the targets that depend on them directly. They keep all reverse dependencies with `--lint-scope closure` or when a dependency version changes. `typecheck` and the test phase of `check` keep all reverse dependencies. Format, lint and typecheck leave out `filegroup`, `genquery`, `genrule`, `starlark_doc_extract` and `test_suite` targets, which report no findings. A format, lint or typecheck phase with no targets prints `no affected targets` and runs nothing.
- `test` and `coverage` keep only test targets.
- `security` and `license` keep only targets a dependency set owns. `security` still runs the secrets scan when any file changed.
- `check --affected` runs the checks, then the affected tests. `check --apply --affected` skips the tests.
- With no changes or no affected targets, dx prints `no affected targets` and exits `0`. With `--diff`, the line goes to stderr and stdout stays empty.

### Remote baselines

When the Bazel options set `--remote_cache` or `--remote_executor`, every run also stores its baseline in that cache. dx supports `grpc://`, `grpcs://`, `http://` and `https://` caches. It sends the same `--remote_header`, `--remote_cache_header`, credential helper and TLS settings as Bazel, and never prints header values. The baseline is compressed and stored as an action cache entry that points at a CAS blob. Each gRPC call opens a new connection, and a call that fails to connect or loses its connection is retried up to `--remote_retries` times (default `5`), waiting from 100 ms up to 5 s between tries.

When there is no local baseline, dx reads the baseline from the remote cache. So a fresh CI runner can plan from the last run of a job that writes to the cache. The remote entry is keyed by the same command, flags and scopes as the local baseline. The key also covers the module name, the Bazel version and the values of pass-through `--action_env`, `--repo_env` and `--test_env` variables. Flags that only say how to reach or use the cache (`--remote_*`, `--noremote_upload_local_results`, `--disk_cache`, `--bes_*`, `--jobs`) are left out of the key, after dx expands `--config` from the rc files. So `--config=ci-pr` and `--config=ci` give the same key, and read-only jobs share entries with the job that writes them. A flag that changes outputs or the test set, such as `--compilation_mode` or `--test_tag_filters`, changes the key.

With `--noremote_upload_local_results`, the default in `dx worktree` slots, dx reads remote baselines but never writes them. With `DX_BASELINE_PUBLISH=false` in the environment, dx also never writes them, whatever the cache flags. With `--noremote_accept_cached`, it does not read them. If the remote cache fails on a miss, the run runs everything and the reason names the error. If saving to the cache fails, dx prints a warning, keeps the local baseline and keeps the run's exit code.

### What widens the scope

| Change | Selects |
| --- | --- |
| `BUILD` or `BUILD.bazel` | Every target in its package plus reverse dependencies. |
| An added `BUILD` | Its package, or the tree under it when the directory is new, and the package that held its files before, plus reverse dependencies. |
| A deleted `BUILD` | The package that now holds its files, plus reverse dependencies. |
| A deleted file | The targets that still name it, else its package plus reverse dependencies. Nothing when the package has no targets or the file was in no package. |
| A file no target uses, inside or outside a package | Nothing. |
| A file that reaches a target a `.bazelrc` passes to a build setting, such as `tools/typos.toml` through `--@rules_dx//config:config_typos=//tools:typos` | Its owning targets and the targets that read the setting, plus reverse dependencies. Lint and format aspects that read the setting do not widen. When a toolchain reads the setting, also the targets that use its toolchain type, plus reverse dependencies. |
| A file that reaches a `toolchain` target in the workspace | Its owning targets plus reverse dependencies, and the targets that use the toolchain's type or the `toolchain_type` an `alias` type resolves to, plus reverse dependencies. When those targets reach another `toolchain` target, also the targets that use its type. `//...` when Bazel cannot list the toolchain's type or its users. |
| A file that reaches a target another `.bazelrc` flag names, such as a toolchain, platform, or an attribute of a `--aspects` aspect | `//...`. |
| A file that reaches a target a dx lint, typecheck, or format aspect attribute names, such as a linter binary | `//...` for `lint`, `typecheck`, `format`, and the `check` phases other than generate and test. `test`, `coverage`, `build`, and the generate and test phases of `check` keep the owning targets plus reverse dependencies. |
| `.bzl` or `.scl` | With a baseline, the targets whose evaluated attributes or rule implementation changed, plus reverse dependencies, and the users of each `package_group` whose packages changed. A target that is new, gone, or not in the baseline counts as changed. A loading package that fails to load or sets `features` in `package()` selects all its targets, and a `toolchain` target that is gone selects `//...`. Without a baseline, the packages that load it, plus reverse dependencies. When a root module extension or `use_repo_rule` loads it, also the users of that extension's repos. When a dx aspect file loads it, directly or through other `.bzl` files, also every target that aspect checks, but only for the commands that run the aspect. `lint`, `format`, and `typecheck` run their own aspects, `check` runs all three, and `docs` runs the docs aspects. A file that only one language's aspect file loads selects only that language's targets. A file shared by many languages' aspects selects the targets of all of them, which can be `//...`. When a registered toolchain package loads it, also the targets that use the type of each selected `toolchain` target and each `toolchain` target the selected targets reach. When the extension's repos are registered as toolchains, named in a `.bazelrc` or by an aspect attribute, or passed by label to another `MODULE.bazel` call, also the users of the repos whose definition changed, as in the next row. When a repository rule in the workspace loads it, also the users of the repos that rule defines. `//...` when a `--aspects` aspect or a registered execution platform or `--platforms` package uses it, or when a BUILD or `.bzl` file does not parse. |
| Root `MODULE.bazel`, a `*.MODULE.bazel` it includes, `MODULE.bazel.lock`, a lock or file an extension tag or override names (such as `Cargo.lock`, `pnpm-lock.yaml`, `go.mod`, `maven_install.json` or a patch), or a `.bzl` a module extension loads | The targets that use the external repos whose Bazel definition changed, plus reverse dependencies. With a baseline, also the targets that evaluate differently, as for a `.bzl` file, such as targets whose rules load `.bzl` files from those repos. A repo of a module extension hub that is gone selects the users of the hub's other repos. Comment and layout edits that change no repo select nothing. |
| A lock or extension input that changes no external repo | `//...`. |
| A changed repo that a toolchain registered by the root `MODULE.bazel` comes from: the repo of the `toolchain` target or of its implementation, another repo of the same module extension, the module that defines that extension, or the repo that defines their repository rule | The targets that use the toolchain's type or the `toolchain_type` an `alias` type resolves to, plus reverse dependencies. When those targets reach a `toolchain` target in the workspace, also the targets that use its type. `//...` when Bazel cannot list the registered toolchains. |
| A changed `register_toolchains` or `register_execution_platforms` call, a changed repo of the module or root module extension a registered execution platform comes from, or a removed repo that is not part of a hub | `//...`. |
| The root `.bazelrc` or a file it imports, `.bazelversion`, `.bazeliskrc`, `.bazelignore`, `REPO.bazel`, `dx.toml`, or a file under `.dx` other than `.dx/local` | `//...`, except for the bazelrc edits below. |
| A nested `MODULE.bazel` or `MODULE.bazel.lock`, a `*.MODULE.bazel` the root does not include, or a `.bazelrc*` file the root `.bazelrc` does not import | Nothing, unless a target uses it as an input. |
| A file under a `local_path_override` path outside the workspace | `//...`. |

A bazelrc edit selects nothing when each line it adds or removes sets only flags of these kinds:

- A flag that only places or sizes a cache, such as `--disk_cache`, `--repository_cache`, `--repo_contents_cache_gc_max_size` or `--experimental_disk_cache_gc_max_size`.
- A flag that only connects to the remote cache, such as `--remote_cache`, `--remote_timeout`, `--remote_retries` or `--remote_upload_local_results`.
- A credential flag, such as `--credential_helper`, `--google_credentials` or `--tls_client_certificate`.
- A flag that only reports or logs, such as `--bes_backend`, `--build_event_binary_file`, `--build_metadata`, `--execution_log_compact_file`, `--profile`, `--color` or `--show_progress`.
- A flag that only sets parallelism or local resources: `--jobs`, `--keep_going`, `--local_resources` or `--experimental_total_worker_memory_limit_mb`.
- `startup --host_jvm_args=` with a heap size (`-Xmx`, `-Xms`, `-Xmn`, `-Xss`), a heap ratio or trim interval such as `-XX:MaxRAMPercentage=50`, or a garbage collector or object header switch such as `-XX:+UseG1GC`.

A line also selects nothing when it sits under another OS's platform config, such as `build:windows` on Linux, that no `--config` names, or under `coverage` for a run without coverage.

Any other flag runs everything, including remote execution flags such as `--remote_executor`, `--remote_default_exec_properties`, `--remote_header` or `--remote_local_fallback`, any other `-X` or `-XX:` JVM option, and any flag dx does not know to be one of these kinds.

### Output

dx prints `dx: affected: resolving changes since baseline <id>` and then a summary on stderr, with `none` for the id when there is no baseline. It names each widening and its reason, for example `dx: affected: 4 targets from 1 changed files since baseline 1a2b3c4d5e6f; widened to //app:all (loads tools/defs.bzl)`. `--quiet`, `--diff`, and `--output=json` print neither.

`--output=json` adds `affected` to `command_started` with `base` (the baseline id, or `none`), `changed_files`, `targets`, `widened` (a list of `scope` and `reason`), `whole_repo`, true when the changes select every target, and `resolved_by`. `resolved_by` is `files` when dx planned from its caches alone, and `bazel` when it had to run Bazel, which starts a Bazel server if none is running. dx caches the rule graph in `.dx/local`, keyed by the BUILD, `.bzl` and MODULE files, the names of all other files, the Bazel options and the dx and Bazel binaries. Slots of one `dx worktree` pool share these entries, so a slot whose tree another slot already planned needs no Bazel. Every plan that resolves also saves its rule graph for the host, locally and in the remote cache, even when the run then fails. When the cache misses, dx starts from that graph, with or without a baseline, and queries only the packages whose `BUILD` file changed, that gained or lost files, or that load a changed `.bzl` or `.scl` file. When `MODULE.bazel`, an included `*.MODULE.bazel` or the lock changed, it also queries the packages of each external repo whose definition or repository rule changed and the packages that load from such a repo. A package that failed to load is queried again on the next change. It queries every package when a changed `.bzl` file defines a module extension or is loaded by `MODULE.bazel`, when the change adds, removes or renames a repo or changes an `override_repo` or `inject_repo`, or when a `.bazelrc`, `.bazelversion`, `.bazelignore` or `REPO.bazel` file changed. The query downloads no external repo. When targets use a repo that is not fetched, dx runs `bazel fetch` for those targets in the host configuration only, so repos that only other platforms select stay unfetched, and queries again. The queries that list the users of a toolchain type and the sources of a scope download no repo either and fetch the same way. dx gives each repo still not fetched the labels its `bazel mod show_repo` definition names, including labels in string attributes and sibling repos of the same module extension. A module repo also gets every repo its repo mapping names. A change to any of them still selects the targets that use the repo. When dx ran the query, text output prints `dx: affected: rule graph query took <s>s; fetched for <n> targets that use unfetched repos, <n> repos left unfetched, <s>s in <n> queries for the labels their definitions name`. `check --affected` adds `tests`. With `--coverage`, `tests` lists the tests of the `test` phase and `coverage_tests` the tests of the `coverage` phase.

With `--plan-only` on `build`, `test`, `coverage` or `check`, `--output=json` prints `command_started` with `affected`, then `command_finished`, and text prints one affected target per line on stdout. Nothing is built, linted or tested, and the exit code is `0`.

With `--plan-only` and file or label scopes on `build`, `test` or `coverage`, text prints one target per line and `--output=json` adds `targets` to `command_started`.

### Why each target was selected

Text prints one line per selected target after the summary, up to 20, then a count of the rest: `dx: affected: //svc:test: svc/handler.rs -> //svc:lib -> //svc:test (changed file svc/handler.rs)`. The chain is the shortest path from the changed file, external repo or widened scope to the target, and a chain longer than six steps shows its first two and last two with `...` between. `--output=json` adds `why` to `affected`, one entry per selected target with `target`, `reason`, `chain` (every label from the changed input to the target) and `from` (`path`, `repo` or `scope`, absent when no changed input is known). When the changes select every target, `why` has one entry for `//...` per reason.

### Errors

All exit `2` unless noted.

- A failed `bazel query`: `query_failed`. A query that cannot start emits `query_launch_failed` and exits `1`.
- `--affected` with `--here`, or with scopes on `generate`, `security`, `license`, or `deploy`.
- `--base` or `--since`: `option "--base" was removed: --affected compares the tree with the last run of the same command`.
- `--plan-only` without `--affected` or a scope, or `check --plan-only` without `--affected`.
