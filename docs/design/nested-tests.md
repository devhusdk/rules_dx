# Nested tests design

This page fixes which tests may run Bazel inside a test, and how they run.

## When

- A nested test proves a claim about a consumer workspace that the main module cannot make: module resolution of a consumer, a release archive, or `dx init` plus `dx generate` on a tree with no BUILD files.
- A claim about what a rule builds is an analysis test or an in-graph fixture test.
- A claim about what `dx` passes to Bazel is a unit test with a fake Bazel that records the argv.
- What Bazel does with a flag is not tested here.

## Harness

- `nested_bazel_test` in `//tools/testing/hermetic:defs.bzl` is the only way to declare a nested test. It sets the tags, the size, the timeout and the environment.
- One test target starts one server. Its cases share the server and run on one thread.
- Cases that need the same consumer use `shared_case`, so a target writes and generates that consumer once.
- Bazel is `//tools/testing:nested_bazel_bin`, the binary pinned by sha256 for the `.bazelversion` release. The harness starts it from runfiles through `//tools/testing:nested_bazel_shim`, never through bazelisk or `PATH`.
- No output base outlives its test binary. The test shuts its server down at exit, a reaper stops the server if the test dies, and a starting test deletes the output user roots that no running test holds.

## Environment

- The test sets `PATH=/dx_no_path` and inherits no host variable.
- `HOME` and every workspace are under `TEST_TMPDIR`. With a shared root on Linux and macOS, the output user root is `<shared>/out/<hash>`, because `TEST_TMPDIR` can be in memory there. Otherwise it is under `TEST_TMPDIR`.
- The nested Bazel reads the rc file that the harness writes and `remote.bazelrc` in the shared root. It reads no home, system or workspace rc.
- Nested actions run with `--spawn_strategy=local`. The test sandbox is the boundary.
- Only the `e2e` consumer tests in `//tools/ci` pass `--spawn_strategy=processwrapper-sandbox` and the `PATH` of the test. The stage0 C runtime and path mapping need a sandbox, and Gazelle runs `env` from the host.
- rules_dx reaches the consumer through `local_path_override` on the `module_srcs` runfiles.

## Shared root

- `DX_NESTED_SHARED` names a root outside the sandbox. The root `.bazelrc` passes it as a valued `--test_env` that is the same constant on every host of an OS, so CI and local runs share test cache keys.
- setup-bazel, `dx test` and `dx coverage` create the root and make it writable in the sandbox. Plain `bazel` needs `test --sandbox_writable_path=/var/tmp/dx-nested` in your user rc. Without it, a test warns and uses private caches.
- Servers share the install base, disk cache, repository cache and repo contents cache in the root.
- The root holds 32 GB or a quarter of its disk, whichever is less, or `DX_NESTED_SHARED_LIMIT` bytes: a half for the repo contents cache, a quarter for the disk cache, and an eighth each for repository downloads and install bases.
- Each part is collected least recently used first and keeps what a running command or test uses. A starting test collects the install bases. A test that ends collects the repo contents and the downloads, because its server can stop before Bazel has collected them. Bazel's collectors start after a command that added to either, and after 1 idle second. They collect the disk cache and what a dead server left behind.
- One test at a time collects, at most once in 5 minutes. It holds a lock on `.collected`, whose modification time is the start of the last collection. Other ending tests skip it.
- A collection deletes at most 1 GB and 256 entries from each cache, or one larger entry, so that the test stays within its timeout. It first empties the trash that a killed test or Bazel left. Trash it cannot delete does not count. A cache can stay over its share until later collections.
- It keeps entries used within 3 hours and repositories that a command leases or the output base of a running test links to. If it cannot read those leases or links, it stops.
- It holds Bazel's lock while it moves a few repositories at a time to Bazel's trash. A stopped Bazel can hold that lock, so it waits at most 10 seconds in total.
- The collection takes no lock of the downloads. It deletes only the file of a download, and a command that misses it downloads it again.
- In CI the root starts empty in every job. No GitHub cache holds it.

## Remote cache

- `remote.bazelrc` holds `--remote_cache` and `--credential_helper`. setup-bazel writes it in CI, and `dx` on your Linux or macOS machine. `dx` leaves it without a remote cache when the cache rejects the key, and when only an environment variable or your own rc holds the key, because a test sees neither.
- The harness rc comes after it, so a nested build only reads the remote cache and builds locally when the cache fails. Only the `e2e` consumer tests in `//tools/ci` upload, because they build the real consumer, and only in CI, where `remote.bazelrc` also holds `--remote_upload_local_results`.
- `remote.bazelrc` is no input of the test. A read-only cache cannot change a result, so CI and local runs share test cache keys.
- The credential helper reads the key from a file. No key reaches the rc, the test environment, the logs or the build events.
- With a remote cache the server starts with `--experimental_remote_repo_contents_cache`, so it takes the external repositories that the outer CI builds uploaded.
- The repo contents cache key must be the same in the outer and the nested Bazel, or the nested server fetches every repository again. The key holds each flag that changes Starlark semantics and each `--repo_env` value that the repository rule declares. An `--incompatible_*` flag that changes Starlark semantics therefore goes in the preset, not in the root `.bazelrc`, and a nested command passes no such flag, `--nocheck_bzl_visibility` included.

## Logs

- Each nested `bazel` and `dx` command prints its duration and Bazel's process summary, also when the test passes.
- When a server ends abruptly, the output gets the end of its `jvm.out` and `java.log`, because the output base is deleted.
- When a full garbage collection leaves most of the heap in use, or a command fails, the log gets a class histogram of the live server. Windows has no `SIGQUIT`, so there it gets only the heap use.

## Inputs

- The result is cached. The inputs are the pinned Bazel, the shim, `module_srcs` and the fixture.
- A nested test that compiles no rules_dx file takes `module_srcs` filtered by `analysis_srcs`, so an edit of a README or a script leaves it cached.
- `tools/testing/analysis_srcs.bzl` lists the names and extensions that the filter keeps. Every other file becomes a symlink to an empty placeholder, so globs still match. A file that a repository rule reads needs its name or extension on that list. The guards fail when a repository records the placeholder as an input.

## Tags and size

- The tag and network rules of `docs/design/tests.md` apply.
- `dx test` skips the `network-consumer` tag unless `--test_tag_filters=` is empty. CI sets that on every run, so pull requests run the nested tests.
- A nested test is `size = "large"` with `timeout = "moderate"`.
- A nested test that runs past 60 seconds cold is split or converted.

## End-to-end tests

- The `e2e` consumer tests in `//tools/ci` run `dx generate --apply` and `dx check` in the `e2e` workspace. They may run past 60 seconds, set `timeout = "long"` or be `enormous`.
- Their consumer gets the `dx` that the outer build compiled as its `dx_prebuilt` asset, so the nested build never compiles `dx`.
- `e2e_generate_test` compiles Gazelle from source in the consumer, as `dx generate` does without a release. The other tests get the Gazelle of the outer build as an asset. `e2e_consumer_test`, `e2e_phases_test` and `e2e_rerun_test` compile the quality tools from source.
- `e2e_prebuilt_test` also gets the tools of a version release that its `dx check` runs, `E2E_RELEASE_TOOLS` in `tools/ci/BUILD.bazel`, as assets. Every other tool source in its `rules_dx` is a placeholder, so a tool that the check compiles fails the test.
- The `file://` URL of an asset is the real path of the file outside the test sandbox, so it is the same on every run.
- `e2e_upgrade_test` analyses the source `@rules_dx//cli/cli:dx` in a bare consumer with `bazel build --nobuild`. That catches the fetch, analysis and repository mapping errors of a consumer without release pins.
