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

## Decisions

| Test | Proves | Decision |
| --- | --- | --- |
| `//cli/cli/tests/cli_argv_e2e:cli_argv_e2e_test` | `dx test` forwards `--test_arg` | Converted to a unit test in `//cli/cli:dx_cli_test` |
| `//tools/testing/consumer:*_consumer_test` | `dx init --apply` on a consumer fixture writes its checked-in files | One in-graph test per fixture, no `manual` |
| `//tools/testing/hermetic:*` golden checks | The consumer manifest matches its golden | In-graph already. Stay |
| `//tools/testing/hermetic:c_*_fixture`, `cpp_*_fixture` | The selected compiler built the binary | In-graph fixtures per toolchain that check the producer string |
| `//tools/testing/hermetic:cpp_rust` | A C/C++ and Rust consumer fetches, builds and tests with no install | Stays nested, on the harness. It reaches the registry |
| `//tools/testing/hermetic:isolation_probe_test` | The isolation layer denies network and host tools | Deleted with the isolation layer |
| `//tools/testing/hermetic:*_maven_pin` | The Maven lock matches a fresh pin | `bazel run` update tools. `consumer_maven_lock_test` stays |
| `//tools/testing/hermetic:cuda_gpu_nested_test` | A GPU test runs through a consumer | Deleted. `cuda_gpu_facts_test` stays |
| `//tools/testing:nested_bazel_harness_test` | The harness runs the pinned Bazel and stops its server | Stays nested |
| `//core/quality/tests:quality_check_smoke_test` | `dx check` reports each phase and diagnostic | Unit test for the events, in-graph fixtures for the diagnostics |

- `tools/docs/support_matrix` lists the in-graph test of a language once its nested test is converted.

## Harness

- `nested_bazel_test` in `//tools/testing/hermetic:defs.bzl` is the only way to declare a nested test.
- One test target starts one server. Its cases share the server and run on one thread.
- `shared_case` keeps a case's workspace for the next case of the same name, so a target writes and generates a consumer once. `//tools/ci:e2e_prebuilt_test` runs its three prebuilt-`dx` cases this way.
- The server stops when the test binary exits.

### Bazel

- Bazel is `//tools/testing:nested_bazel_bin`, the binary pinned by sha256 for the `.bazelversion` release, read from runfiles.
- The harness starts it through `//tools/testing:nested_bazel_shim`.
- No bazelisk, no `DX_NESTED_BAZEL`, no `PATH` lookup.

### Environment

- The test sets `PATH=/dx_no_path` and inherits no host variable. `NESTED_BAZEL_ENV_INHERIT` is deleted.
- `HOME` and every workspace are under `TEST_TMPDIR`. On Linux and macOS with a shared root (below), the output user root is `<shared>/out/<hash>`, off the tmpfs sandbox. Otherwise it is under `TEST_TMPDIR`.
- One nested server and output base serve every case of a test binary. The server starts with `--max_idle_secs=60`. At exit the test shuts the server down and deletes its output user root; a reaper stops the server if the test dies. A starting test deletes the output user roots no running test holds. No output base outlives its test binary.
- No slot root on the host. `DX_NESTED_BAZEL_ROOT`, `DX_NESTED_BAZEL_DISK_CACHE` and `DX_NESTED_BAZEL_REPOSITORY_CACHE` are deleted.
- The nested Bazel reads one rc file that the harness writes. It reads no host home, system or workspace rc.
- Every nested Bazel reads `remote.bazelrc` in the shared root (below) when that file exists. It holds `--remote_cache` and `--credential_helper`; setup-bazel writes it in CI. The harness rc comes after it, so nested builds only read the remote cache and fall back to a local build when it fails. The file is no input of the test: a read-only cache cannot change a result, so CI and local runs share test cache keys. The helper reads the key from a file next to it, so no key reaches the rc, the test env, the logs or the build events. With a remote cache the nested server also starts with `--experimental_remote_repo_contents_cache`, like the outer CI server, so a cold job takes external repositories from the remote cache instead of fetching and extracting them again. The `--incompatible_*` flags that change Starlark semantics are in the preset, not the root `.bazelrc`, so a repository has the same repo contents cache key in the outer and the nested Bazel, and a nested Bazel takes the repositories the outer CI builds uploaded. Each nested `bazel` and `dx` command prints its duration and Bazel's process summary to the test log, also when the test passes. When a nested server terminates abruptly, the command's output gets the last 100 lines of that server's `jvm.out` and `java.log`, so the test log keeps the crash reason after the output base is deleted. Every nested server starts with `-XX:+PrintClassHistogram`. A command run through `Case::capture` reads the `java.log` of each output base every 10 seconds. When a full GC leaves 75% of the heap in use, or the command fails, it sends the live server `SIGQUIT` and prints the class histogram the JVM writes to `server/jvm.out`, cut to the top 60 rows. After each command it prints the most heap still in use after a full GC. Windows has no `SIGQUIT`, so there it prints only the heap use. Only the `e2e` consumer tests in `//tools/ci`, which build the real consumer, upload results. They also pass `--spawn_strategy=processwrapper-sandbox` and the PATH of the test: the stage0 C runtime and path mapping need a sandbox, and Gazelle runs `env` from the host.
- The root `.bazelrc` passes `DX_NESTED_SHARED`, a root outside the sandbox, as a valued `--test_env` that is the same constant on every host of an OS (`/var/tmp/dx-nested`, `D:/dx-nested` on Windows), so CI and local runs share test cache keys. setup-bazel creates it and makes it writable in the sandbox; `dx test` and `dx coverage` create it and pass `--sandbox_writable_path` on Linux and macOS unless an rc or the command line sets that flag. Plain `bazel` needs `test --sandbox_writable_path=/var/tmp/dx-nested` in your user rc, or a test warns and uses private caches. Servers share its install base, disk cache, repository cache and repo contents cache. The root holds 32 GB (`DX_NESTED_SHARED_LIMIT` in bytes), split between four collectors, least recently used first:
  - disk cache, a quarter: Bazel's `--disk_cache_gc_max_size`, once the server is idle for 1 second.
  - repo contents cache, a half: Bazel's `--repo_contents_cache_gc_max_size`, at the end of a command, sparing repositories a running server uses.
  - repository cache downloads, an eighth: Bazel's `--experimental_repository_cache_gc_max_size`, once the server is idle for 1 second.
  - install bases, an eighth: a starting test, sparing the ones running tests use.

  In CI the root starts empty in every job: no GitHub cache holds it, so nested Bazel fetches what the job's tests need.
- Nested actions run with `--spawn_strategy=local`. The test sandbox is the boundary.

### Repository inputs

- rules_dx reaches the consumer through `local_path_override` on the `module_srcs` runfiles.
- A nested Bazel reaches the network: it resolves `bcr.bazel.build` and fetches through the shared repository cache.
- `dx run //tools/testing:locks -- --check` records the root lock from scratch, restores it and fails on a diff.

### Tags

- No `local`, `no-sandbox`, `no-cache`, `no-remote`, `external` or `manual`.
- Every nested test has `requires-network` and `network-consumer`, so `dx test` skips it unless `--test_tag_filters=` is empty. CI sets `--test_tag_filters=` on every run, so an affected nested test runs on a pull request. `NESTED_BAZEL_NETWORK_ENV` and `STARTER_CONSUMER_TAGS` are deleted.
- A nested test keeps `resources:nested_bazel:1`, `resources:cpu:2` and `resources:memory:1408`. Its inner server runs with a 1 GB heap (`DX_NESTED_BAZEL_HEAP` overrides it). `nested_bazel_test(heap_mb = ...)` gives one test a larger heap and raises its memory tag by the same amount. `//tools/ci:e2e_consumer_test` takes 4096 MB: with the remote cache flags, Bazel holds a 128 KiB zstd input buffer for each compressed blob in flight, and up to `--remote_max_connections` × 100 = 25,600 run at once, so the buffers alone can reach 3.2 GB beside about 310 MB of other live data. The test wrapper turns the cpu tag into a `testing.ExecutionInfo` requirement of the test action, so compile and quality actions of the target reserve no extra CPUs.
- The result is cached. Its inputs are the pinned Bazel, the shim, `module_srcs` and the fixture.
- A nested test that compiles no rules_dx file, like the prebuilt guards, the prebuilt runtimes consumer test, `e2e_prebuilt_test` and `e2e_upgrade_test`, takes `module_srcs` filtered by `analysis_srcs` instead. It keeps files with the extensions `.bazel`, `.build`, `.bzl`, `.json`, `.lock`, `.mod`, `.patch`, `.sum`, `.toml` and `.yaml`, and files named `.bazelignore`, `.bazelversion`, `.npmrc`, `BUILD` and `dscanner_githash.txt`. Every other file becomes a symlink to one empty placeholder file, so globs still match. The consumer reads `rules_dx` from the runfiles tree, so editing a README or a script leaves the test cached and editing a kept file reruns it. The guards fail when a repository records the placeholder as an input; a file a repository reads needs its extension or name on the list.

### Size

- A nested test is `size = "large"` with `timeout = "moderate"`.
- A nested test that runs past 60 seconds cold is split or converted. The `e2e` consumer tests are the exception: they replace the CI steps that ran the `e2e` workspace, and `e2e_consumer_test` is `enormous`. It runs `dx generate --apply` once, then `dx check` in that workspace on one nested server. Its consumer gets the `dx` the outer build compiled as its `dx_prebuilt` asset, so the nested build compiles gazelle and the quality tools from source but not `dx` a second time. The `file://` URL of an asset an `e2e` test passes is the real path of the file outside the test sandbox, the same on every run. Before `dx check`, it analyses the source `@rules_dx//cli/cli:dx` with `bazel build --nobuild`, which catches the fetch, analysis and repo mapping errors of a consumer without release pins.
