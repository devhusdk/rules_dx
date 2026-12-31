# Tests design

These rules hold for every test. `docs/design/test-guards.md` covers the guards that check them, and `docs/design/conformance.md` the tests every language has.

## Default set

- `bazel test` on a package pattern runs every test in it. Only a conformance subject and the targets of `//tools/api/entry_macros_test` carry the `manual` tag.
- A test for only some platforms says so with `target_compatible_with`, not a tag.

## Sandbox and cache

- Every test runs sandboxed and has its result cached. No test carries `local`, `no-sandbox`, `no-cache`, `no-remote` or `exclusive`.
- A resource that Bazel can count is declared with a `resources:<name>:<n>` tag. On a test, the tag reserves for the test action alone, not for its build and check actions. The private binary of a bench or fuzz macro still passes the tag to its own actions.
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
- A target tagged `no-format`, `no-lint`, `no-lint-<tool>` or `no-typecheck` also carries `negative-fixture` or `issue-<number>`. `negative-fixture` marks a fixture that is broken on purpose or tests the tag. `issue-<number>` names the open issue of a known gap. `//tools/testing/opt_out_tags` checks this.
- An analysis failure is asserted on the non-test target, with `failure_test`, or with one `failure_tests` table for several targets of a package. Both come from `//core:failure_test.bzl`.
- A language test that must fail is a conformance subject.
- A compile that must fail is a `manual` target in a `compile_failures_test` from `//tools/testing/hermetic:compile_log.bzl`. The test runs the failing action itself and checks its exit code and message.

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
