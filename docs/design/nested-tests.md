# Nested tests design

Which tests may run Bazel inside a test, and how.

## When

- A nested test proves what the main module cannot: a consumer's module resolution, a release archive, or `dx init` plus `dx generate` without BUILD files.
- What a rule builds is an analysis or in-graph fixture test. What `dx` passes to Bazel is a unit test with a fake Bazel.
- What Bazel does with a flag is not tested.

## Harness

- `nested_bazel_test` in `//tools/testing/hermetic:defs.bzl` is the only way to declare a nested test. It sets the tags, the size, the timeout and the environment.
- A test target starts one server. Its cases share it on one thread.
- Cases that need the same consumer use `shared_case`, which writes and generates it once.
- Cases that each check what a command fetches call `empty_output_base` first.
- Bazel is `//tools/testing:nested_bazel_bin`, the binary pinned by sha256 for the `.bazelversion` release. The harness starts it through `//tools/testing:nested_bazel_shim`, never through bazelisk or `PATH`.
- No output base outlives its test binary. The test shuts its server down at exit, a reaper stops it if the test dies, and a starting test deletes the output user roots no running test holds.

## Environment

- The test sets `PATH=/dx_no_path` and inherits `NODE_EXTRA_CA_CERTS` and `SSL_CERT_FILE`, so pnpm and uv trust the registry certificates behind a TLS proxy.
- `HOME` and every workspace are under `TEST_TMPDIR`. With a shared root on Linux and macOS, the output user root is `<shared>/out/<hash>`. Otherwise it is under `TEST_TMPDIR`.
- The nested Bazel reads the harness rc and `remote.bazelrc` in the shared root. It reads no home, system or workspace rc, but takes the `javax.net.ssl` flags of `/etc/bazel.bazelrc`.
- Nested actions run with `--spawn_strategy=local`. The test sandbox is the boundary.
- Only the `e2e` consumer tests in `//tools/ci` pass `--spawn_strategy=processwrapper-sandbox` and the `PATH` of the test.
- rules_dx reaches the consumer through `local_path_override` on the `module_srcs` runfiles.

## Shared root

- `DX_NESTED_SHARED` names a root outside the sandbox. The root `.bazelrc` passes it as a valued `--test_env`, the same constant on every host of an OS, to share test cache keys.
- setup-bazel, `dx test` and `dx coverage` create the root and make it writable in the sandbox. Plain `bazel` needs `test --sandbox_writable_path=/var/tmp/dx-nested` in your user rc. Without it, a test warns and uses private caches.
- Servers share the install base, disk cache, repository cache and repo contents cache in the root.
- `registry-hashes.json` in the root holds the hashes of the `bcr.bazel.build` files that nested servers wrote to a `MODULE.bazel.lock`. The harness adds them to each lock it copies from the root module, so a server reads those files from the repository cache. Bazel skips the yanked version check of a module whose `source.json` hash is in the lock, so nested servers do not notice when a module version in the file is yanked. The hashes of the root lock win. You can delete the file at any time.
- The root holds 32 GB or a quarter of its disk, whichever is less, or `DX_NESTED_SHARED_LIMIT` bytes: a half for the repo contents cache, a quarter for the disk cache, and an eighth each for repository downloads and install bases.
- Each part is collected least recently used first and keeps what a running command or test uses. A starting test collects the install bases. A test that ends collects the repo contents and the downloads, and Bazel's idle collectors collect the disk cache and what a dead server left behind.
- One test at a time collects, at most once in 5 minutes, under a lock on `.collected`.
- A collection empties leftover trash, then deletes per cache at most 1 GB and 256 entries, or one larger entry.
- It keeps entries used within 3 hours, or 15 minutes when the disk has less free than the root's limit, and repositories that a command leases or the output base of a running test links to. If it cannot read those, it stops.
- It moves a few repositories at a time to Bazel's trash under Bazel's lock, waiting at most 10 seconds in total.
- Of a download it deletes only the file, without a lock.
- CI's root starts empty, so a job under 3 hours collects only on low disk.

## Remote cache

- `remote.bazelrc` holds `--remote_cache` and `--credential_helper`. `dx` is its only writer, in CI and on every machine. When your rc names a credential helper, `dx` runs it without your environment, as a nested test does, and writes it only if it still answers a key. Without such a helper, a key in an environment variable or in your rc gives nested tests no remote cache. The same holds when the cache rejects the key.
- The harness rc comes after it, so a nested build only reads the remote cache and builds locally when the cache fails. Only the `e2e` consumer tests in `//tools/ci` upload, which build the real consumer, and only in CI, where `remote.bazelrc` also holds `--remote_upload_local_results`.
- `remote.bazelrc` is no input of the test, so CI and local runs share test cache keys.
- The credential helper reads the key from a file. No key reaches the rc, the test environment, the logs or the build events.
- With a remote cache the server starts with `--experimental_remote_repo_contents_cache`, so it takes the repositories that CI uploaded.
- The repo contents cache key must be the same in the outer and the nested Bazel, or the nested server fetches every repository again. The key holds each flag that changes Starlark semantics and each `--repo_env` value that the repository rule declares. An `--incompatible_*` flag that changes Starlark semantics therefore goes in the preset, not in the root `.bazelrc`, and a nested command passes no such flag, `--nocheck_bzl_visibility` included.

## Logs

- Each nested `bazel` and `dx` command prints its duration and Bazel's process summary, even on a pass.
- The harness copies each command's Bazel profile to the test outputs. CI adds them to `dx-profiles`.
- When a server dies, the output gets the end of its `jvm.out` and `java.log`.
- On a failed command or a nearly full heap, the log gets a class histogram of the server, or on Windows the heap use.

## Inputs

- The result is cached. Its inputs are Bazel, the shim, `module_srcs` and the fixture.
- A nested test that compiles no rules_dx file takes `module_srcs` filtered by `analysis_srcs`, so an edit of a README or a script leaves it cached.
- `tools/testing/analysis_srcs.bzl` lists the names and extensions the filter keeps. Every other file becomes a symlink to an empty placeholder, so globs still match. A file a repository rule reads must be on that list. The guards fail when a repository records the placeholder as an input, and when no file of their tree is a placeholder.

## Tags and size

- The tag and network rules of `docs/design/tests.md` apply.
- `dx test` skips the `network-consumer` tag unless `--test_tag_filters=` is empty. CI sets that on every run.
- A nested test is `size = "large"` with `timeout = "moderate"`, or `"long"` for the prebuilt guard.
- A nested test past 60 seconds cold is split or converted, except a fetch guard, because a split adds a server.

## End-to-end tests

- The `e2e` consumer tests in `//tools/ci` run `dx generate --apply` and `dx check` in the `e2e` workspace. They may run past 60 seconds, be `"long"` or `enormous`.
- Their consumer gets the outer build's `dx` as its `dx_prebuilt` asset.
- `e2e_generate_test` compiles Gazelle from source in the consumer, as `dx generate` does without a release. The others get the outer build's Gazelle as an asset. `e2e_source_test` compiles the quality tools from source.
- `e2e_prebuilt_test` also gets the tools of a version release that its `dx check` runs, `E2E_RELEASE_TOOLS` in `tools/ci/BUILD.bazel`, as assets. Every other tool source in its `rules_dx` is a placeholder, so a tool the check compiles fails the test.
- The `file://` URL of an asset is the file's real path outside the test sandbox, the same on every run.
- `e2e_upgrade_test` analyses the source `@rules_dx//cli/cli:dx` in a bare consumer with `bazel build --nobuild`. That catches the fetch, analysis and repository mapping errors of a consumer without release pins.
