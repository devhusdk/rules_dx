# Tests design

These rules hold for every test. `docs/design/test-guards.md` covers the guards that check them.

## Default set

- `bazel test` on a package pattern runs every test in it. Only a conformance subject and the targets of `//tools/api/entry_macros_test` carry the `manual` tag.
- A test for only some platforms says so with `target_compatible_with`, not a tag.

## Sandbox and cache

- Every test runs sandboxed and has its result cached. No test carries `local`, `no-sandbox`, `no-cache`, `no-remote` or `exclusive`.
- A resource that Bazel can count is declared with a `resources:<name>:<n>` tag.
- A test reads only its declared inputs, never the checkout or the home directory.
- A test writes only under `TEST_TMPDIR` and its declared outputs.

## Network

- Only a nested test and an upstream check reach another machine. Both carry `requires-network`.
- An upstream check compares a file here with what a third party serves, such as license terms or release archives. Only a check whose answer changes while the file does not carries `external`, so Bazel runs it every time.
- Any other test reaches only a server it starts or a declared device, over loopback. It carries `requires-network` only if a sandbox blocks that address.

## Host tools

- Every program a test starts is a runfile or comes from a pinned toolchain checked by `sha256`.
- A test starts a program by its runfiles path with an empty `PATH`.
- `docs/design/host-tools.md` applies to tests.

## Devices

- A test that needs a device the machine may lack is incompatible until the machine declares the device with build flags.
- The declared device is an input of the test. The test fails when it finds another device.
- Its rule behaviour is also proven by a unit, analysis or in-graph fixture test that needs no device.
- `--@rules_dx//android:emulator_serial=<serial>` declares an Android emulator. Its tests read the serial from `//android:declared_emulator` and are incompatible under `//android:emulator_undeclared`.
- `--@rules_dx//apple:simulator_runtime=<version>` declares an iOS simulator runtime. Its tests read the runtime and the Xcode version from `//apple:declared_simulator` and are incompatible under `//apple:simulator_undeclared`. Unit tests spawn in the host template simulator without booting it. A test that installs an app boots it when it is shut down, installs, then uninstalls and shuts it down again. A test that installs an app holds that simulator's lock (`apple/private/tools/ops/src/sim_lock.rs`), because a Bazel resource counts for one server only. `apple_ios_app_test` boots the template when it is shut down and shuts down what it booted. It stays compatible without the flag: it then boots a simulator of its own, as it does when the declared runtime or device differs from its own.
- A device test carries a `resources:<device>:1` tag. The root `.bazelrc` sets `--local_resources=<device>=<n>`.

## Test kinds

A test is the first of four kinds that can prove the behaviour.

| Kind             | What it is                                                                                    | Allowed when                                                                                              |
| ---------------- | --------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| Unit             | A `rust_test`, or a Starlark unit test over pure functions.                                   | The behaviour is a function of its arguments or of declared files.                                        |
| Analysis         | A Starlark analysis test over providers, actions and failures.                                | The behaviour is what a rule declares: providers, action arguments, inputs, outputs or an analysis error. |
| In-graph fixture | A test that depends on real fixture targets in this workspace and checks their built outputs. | The behaviour needs an action to run.                                                                     |
| Nested           | A test that runs a second Bazel in a consumer workspace.                                      | No other kind can prove the same thing. It uses the harness of `docs/design/nested-tests.md`.             |

- A fixture is a library, binary or file target, or a conformance subject.
- A fixture whose test proves a property of a test rule is a test target.

## Speed

- The target is under 1 second per test.

## Expected failures

- A target that must fail is a `testonly` non-test executable such as `starlark_binary`.
- A passing test runs that executable from runfiles and asserts its exit code and output.
- A target tagged `no-format`, `no-lint` or `no-typecheck` also carries `negative-fixture` or `issue-<number>`. `negative-fixture` marks a fixture that is broken on purpose or tests the tag. `issue-<number>` names the open issue of a known gap. `//tools/testing/opt_out_tags` checks this.
- An analysis failure is asserted on the non-test target, with `failure_test`, or with one `failure_tests` table for several targets of a package. Both come from `//core:failure_test.bzl`.
- A language test that must fail is a conformance subject.
- A compile that must fail is a `manual` target in a `compile_failures_test` from `//tools/testing/hermetic:compile_log.bzl`. The test runs the failing action itself and checks its exit code and message.

## Conformance

- Every directory with a `lang.json` calls `dx_conformance_suite` from `//tools/testing/conformance:defs.bzl` once, in `<lang>/tests/conformance/BUILD.bazel`.
- The package declares fixtures: files and targets of the rules and macros the language exports. The suite declares every test and holds every assertion.

| Test                | Passes when                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `build_test`        | The fixture binary prints the expected line and exits 0.                                                                                                                                                                                                                                                                                                                                                                          |
| `pass_test`         | The passing subject test, built without `collect_code_coverage`, exits 0.                                                                                                                                                                                                                                                                                                                                                         |
| `fail_test`         | The failing subject test, built the same way, exits non-zero and names its failing case.                                                                                                                                                                                                                                                                                                                                          |
| `empty_test`        | The suite's `empty` subject, a test target that loads its framework and has no test case, exits non-zero and says so. A suite without this subject or a `not_applicable` reason fails to load.                                                                                                                                                                                                                                    |
| `coverage_test`     | The passing subject test, built with `collect_code_coverage`, writes LCOV with a hit on the fixture library.                                                                                                                                                                                                                                                                                                                      |
| `coverage_off_test` | The passing subject test, built without `collect_code_coverage` under the coverage environment, reports no fixture library hit. It follows `coverage_test`'s `not_applicable` entries.                                                                                                                                                                                                                                            |
| `identical_test`    | `rebuilt_identical_test` builds the fixture binary and the suite's `identical` targets twice, and every output and generated runfile is the same. A suite with no target to build fails to load.                                                                                                                                                                                                                                  |
| `build_tools_test`  | A build of the fixture binary, the passing subject test and the suite's `identical` targets reaches exactly the check tools that the suite's `build_tools` maps to a reason.                                                                                                                                                                                                                                                      |
| `lint_test`         | The lint aspect reports nothing on the clean fixture.                                                                                                                                                                                                                                                                                                                                                                             |
| `lint_error_test`   | The lint aspect reports the expected rule, file and line on the dirty fixture.                                                                                                                                                                                                                                                                                                                                                    |
| `format_test`       | The format aspect reports nothing on the clean fixture.                                                                                                                                                                                                                                                                                                                                                                           |
| `format_error_test` | The format aspect reports the unformatted fixture file.                                                                                                                                                                                                                                                                                                                                                                           |
| `lock_test`         | The fixture binary imports a package pinned by the checked-in lockfile. The lock check rejects a lockfile without it.                                                                                                                                                                                                                                                                                                             |
| `cross_test`        | The fixture binary, built for another platform of the language, has that platform's object format, OS and CPU. When the suite's `cross_runfile_platforms` says that the platform emulates another one for the language's runtime, such as Julia on `windows_arm64`, the CPU is the emulated one. For an `.msix` package, the manifest's `ProcessorArchitecture` names that CPU and the packed executable has that format and CPU. |
| `runfiles_test`     | The fixture binary reads a `data` file through the language's runfiles library and prints it. With a `tree_only` reason, the manifest-only run must fail, except on Windows, where the launcher finds its own runfiles directory.                                                                                                                                                                                                 |

- A subject test is a fixture declared with the suite's `subject_rule`: a rule or macro of the language that declares a test target.
- A language without one lists `pass_test`, `fail_test`, `empty_test` and `coverage_test` in `not_applicable`.
- A suite test is an in-graph fixture test with `size = "small"` that runs a subject from runfiles with Bazel's test environment.
- `lang.json` `platforms` is never empty. A suite test runs on each of them and is incompatible on any other.
- The suite's `not_applicable` maps a test, or a test and platform, to a reason. Nothing else omits a suite test.
- `tools/testing/conformance/pending.bzl` holds a `<lang> identical_test <platform> #<issue> <difference>...` line per platform where a run of `identical_test` showed differences, such as `Javac:.jdeps`; `*` is every `lang.json` platform. The test still runs. It fails on any other problem and once a listed difference is gone, so the entry has to go. Only `msix` may list differences as `intermittent`, with the reason; those may be absent. A line for any other suite test fails to load, so no pending test is skipped.
- The suite declares `:manifest`, compatible on every platform, with no dependency on a suite test. It records the label, the reason or `pending` of each test on each platform.
- `//tools/testing/conformance:manifest` depends on the `:manifest` of every language in `@dx_langs//:langs.bzl`. A language without a suite fails its build.
- The build of `docs/support-matrix.md` fails when the manifest lacks a suite test on one of a language's platforms.

## Wrapper upstream

- A public test wrapper is the test. Its private `<name>_upstream` target is the executable the wrapper runs.
- `native_test` has no `<name>_upstream` target. Its `upstream` is its `src`: an executable target or file.
- `DX_UPSTREAM_TAG` in `core/wrapper.bzl` is `manual`. `dx_upstream_tags` is its only writer.
- Every private upstream target carries it. Libraries with `min_os` are `manual` too.
- Expected-tag data names the upstream tag as `DX_UPSTREAM_TAG`, never as a string.
- A tag-forwarding probe uses a tag that is not banned.

## Bench and fuzz

- A bench target is a test tagged `dx-bench`. It runs a bounded run that fits its size.
- `dx bench` runs it and reads its `dx-bench.json`.
- A fuzz target is a `testonly` binary tagged `dx-fuzz`. `dx fuzz` runs its `<name>_run` runner for a time budget.
- No bench or fuzz macro adds `manual` to a target it declares.

## Workflows

- A workflow `run:` script holds no logic a test must run; gate logic is a GitHub expression or a Rust binary.

## Duplicates

- A test that cannot fail, or proves what another test already proves, is deleted.
