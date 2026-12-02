# Nested tests design

This page fixes which tests may run Bazel inside a test, and how they run.

## Kinds

- A unit test checks code with no Bazel. It covers what `dx` hands to Bazel: a fake Bazel records the argv.
- An analysis test checks providers, actions and failures of a rule.
- An in-graph fixture is a target in the main module that the default test set builds and runs.
- A nested test starts a Bazel server inside a test.
- A nested test is only for a claim about a consumer workspace the main module cannot make: module resolution of a consumer, a release archive, `dx init` plus `dx generate` on a tree with no BUILD files.
- A claim about what a rule builds is an analysis test or an in-graph fixture.
- A claim about what `dx` passes to Bazel is a unit test.
- What Bazel does with a flag is not tested here.

## Floor

Measured on Linux x86_64 with the pinned Bazel 9.3.1, an empty module and one write action:

| Step | Time |
| --- | --- |
| Server start, install base extracted | 1.3 s |
| Server start, install base present | 0.9 s |
| Module resolution | 5.7 s |
| Analysis and execution | 0.3 s |
| Second build, same server | 0.04 s |

- A cold nested test takes 7 seconds before it loads rules_dx. No nested test runs under 1 second.
- Only a cached result meets the 1 second target.
- A test that must run under 1 second uncached is converted.

## Decisions

| Test | Proves | Decision |
| --- | --- | --- |
| `//cli/cli/tests/cli_argv_e2e:cli_argv_e2e_test` | `dx test` forwards `--test_arg` | Converted to a unit test in `//cli/cli:dx_cli_test` |
| `//tools/testing/consumer:*_consumer_test` | `dx init --apply` on a consumer fixture writes its checked-in files | One in-graph test per fixture, no `manual` |
| `//tools/testing/hermetic:*` golden checks | The consumer manifest matches its golden | In-graph already. Stay |
| `//tools/testing/hermetic:c_*_fixture`, `cpp_*_fixture` | The selected compiler built the binary | In-graph fixtures per toolchain that check the producer string |
| `//tools/testing/hermetic:cpp_rust` | A C/C++ and Rust consumer fetches, builds and tests with no install and no network | Stays nested, on the harness |
| `//tools/testing/hermetic:isolation_probe_test` | The isolation layer denies network and host tools | Deleted with the isolation layer |
| `//tools/testing/hermetic:*_maven_pin` | The Maven lock matches a fresh pin | `bazel run` update tools. `consumer_maven_lock_test` stays |
| `//tools/testing/hermetic:cuda_gpu_nested_test` | A GPU test runs through a consumer | Deleted. `cuda_gpu_facts_test` stays |
| `//tools/testing:nested_bazel_harness_test` | The harness runs the pinned Bazel offline and stops its server | Stays nested |
| `//core/quality/tests:quality_check_smoke_test` | `dx check` reports each phase and diagnostic | Unit test for the events, in-graph fixtures for the diagnostics |
| `//deploy/private/release/tests:quickstart_consumer_test` | The README quickstart (`dx init --no-generate`) runs as written | Stays nested, on the harness |
| `//deploy/private/release/tests:candidate_consumer_test` | A release archive works through a registry with no override, with a Swift package on BCR rules_swift (Linux x86_64) | Stays nested, on the harness |
| `//deploy/private/release/tests:bcr_consumer_test` | `bcr_test_module` runs its presubmit targets | Stays nested, on the harness |
| `//deploy/private/release/tests:dx_commands_test` | Every `dx` command runs on one consumer. `release_consumer_lib_test` checks that each command has a case | Stays nested, on the harness |
| `//examples/adopt-polyglot:consumer_test` | `dx init` and `dx generate` adopt a tree with no BUILD files, twice with no change | Stays nested, on the harness |

- `tools/docs/support_matrix` lists the in-graph test of a language once its nested test is converted.

## Harness

- `nested_bazel_test` in `//tools/testing/hermetic:defs.bzl` is the only way to declare a nested test.
- One test target starts one server. Its cases share the server and run on one thread.
- The server stops when the test binary exits.

### Bazel

- Bazel is `//tools/testing:nested_bazel_bin`, the binary pinned by sha256 for the `.bazelversion` release, read from runfiles.
- The harness starts it through `//tools/testing:nested_bazel_shim`.
- No bazelisk, no `DX_NESTED_BAZEL`, no `PATH` lookup.

### Environment

- The test sets `PATH=/dx_no_path` and inherits no host variable. `NESTED_BAZEL_ENV_INHERIT` is deleted.
- `HOME`, the output user root and every workspace are under `TEST_TMPDIR`.
- No slot root on the host. `DX_NESTED_BAZEL_ROOT`, `DX_NESTED_BAZEL_DISK_CACHE` and `DX_NESTED_BAZEL_REPOSITORY_CACHE` are deleted.
- The nested Bazel reads one rc file that the harness writes. It reads no host home, system or workspace rc.
- The nested Bazel uses no remote cache.
- setup-bazel passes `DX_NESTED_SHARED`, a root outside the sandbox, as a valued `--test_env`. Servers share its install base and disk cache; fetch caches are per cache set. A starting test trims it to 6 GB, oldest first, sparing what running tests hold.
- `nested_bazel_test(caches = "private")` opts out, for cold or fetch-failure tests. Record mode shares the install base and disk cache and keeps its fetch caches private.
- Nested actions run with `--spawn_strategy=local`. The test sandbox is the boundary.

### Repository inputs

- rules_dx reaches the consumer through `local_path_override` on the `module_srcs` runfiles.
- A test with `BUILT_TOOLS_DATA` and `BUILT_TOOLS_ENV` passes the dx, launcher, runtime and gazelle the outer build built. `compose::built_tool_assets` serves them as root `asset` tags with `file://` URLs.
- A consumer has a checked-in `MODULE.bazel.lock`. The nested Bazel runs with `--lockfile_mode=error`.
- Every file the consumer downloads is a test input: registry files, module archives, toolchain archives.
- `nested_repository_cache` declares them. It reads a checked-in list of URL and hex digest, one `http_file` per entry, and gives a manifest of digest to runfile.
- The digest is the checksum Bazel keys the repository cache with: sha256, or sha384 or sha512 for a download with that integrity.
- The harness builds a repository cache from the manifest and passes `--repository_cache`.
- A nested test declares one cache set with `nested_bazel_test(cache = "<set>")`.
- The downloader config blocks every host, `bcr.bazel.build` included.
- A missing entry fails with the URL.
- `bazel test --config=nested_record //...` runs every test tagged `nested-cache` online with `DX_NESTED_BAZEL_NETWORK=1`. `nested_bazel_test(cache = ...)` adds the tag. In record mode the test writes `<set>.txt` and `<set>.MODULE.bazel.lock` to its undeclared outputs, one record per shard for a sharded test.
- Other hosts record through evidence.yml with `flags=--config=nested_record`; `harness.txt` is the union of the host records.
- The test calls `case.use_lock("<set>")` where it needs the checked-in lock; in record mode that call removes the lock and registers the workspace.
- Each ending case rewrites the record from every workspace registered so far, so a failing test still uploads it. The exit hook rewrites it once more and fails on a missing lock.
- `bazel run //tools/testing:nested_cache_update -- --host <host> <dir>...` unions the `<set>.txt` of every `nested_cache` directory under the given directories by URL, fails on a URL with two digests, and replaces `tools/testing/nested_cache/records/<host>`. It then rewrites each `tools/testing/nested_cache/<set>.txt` as the union of all host records. `--hosts <dir>` replaces one host per `record-<host>` directory, and `--out <dir>` only writes the union. It ignores the locks.
- `bazel run //tools/testing:consumer_locks` records the fixture locks. `--records <dir>` takes the locks no fixture records from the test records, and `--from <dir>` takes the locks other hosts recorded and fails unless each is byte-identical. Every committed lock keeps one `general` entry per extension.
- `lock-refresh.yml` refreshes a same-repo pull request on Linux and pushes `lock: refresh` to its branch, the root lock before the nested records. The `lock-refresh-all-hosts` label records on every host in `tools/ci/input_validation/hosts.txt` and pushes the merged records instead. Each night the same all-hosts record opens an auto-merge pull request. A Linux refresh replaces only the `linux_x86_64` record, so URLs only another host fetches stay until that host re-records.
- The list is the registry files, module archives, patches and overlays of the lock, and every checksummed download in the Bazel workspace rules log. None is hand-edited.
- `//core/modules:consumer_deps_test` fails a PR that bumps a registry `bazel_dep` until the same PR re-records every nested cache set.

### Tags

- No `local`, `no-sandbox`, `no-cache`, `no-remote`, `external`, `requires-network` or `manual`.
- `NESTED_BAZEL_NETWORK_TAGS`, `NESTED_BAZEL_NETWORK_ENV`, `STARTER_CONSUMER_TAGS` and `QUALIFICATION_TAGS` are deleted.
- A nested test keeps `resources:nested_bazel:1`, `resources:cpu:2` and `resources:memory:2560`.
- The result is cached. Its inputs are the pinned Bazel, the shim, `module_srcs`, the cache sets and the fixture.

### Size

- A nested test is `size = "large"` with `timeout = "moderate"`.
- A nested test that runs past 60 seconds cold is split or converted.
