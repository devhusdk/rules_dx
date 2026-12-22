# Tests design

Every test target and test macro follows these rules.

## Default set

- Every test runs in the default set: `bazel test` on its package pattern selects it. A conformance subject is the one exception.
- No test carries the `manual` tag, except a conformance subject.
- A test for only some platforms says so with `target_compatible_with`, not a tag.

## Sandbox and cache

- Every test runs sandboxed and has its result cached.
- No test carries `local`, `no-sandbox`, `no-cache`, `no-remote`, `external` or `requires-network`.
- A test reads only its declared inputs: never the checkout, the home directory or the network.
- A test writes only under `TEST_TMPDIR` and its declared outputs.

## Host tools

- Every program a test starts is a runfile or comes from a pinned toolchain checked by `sha256`.
- A test starts a program by its runfiles path with an empty `PATH`.
- The rules in `docs/design/host-tools.md` apply to tests.

## Exclusive

- `exclusive` is not allowed.
- A resource that Bazel can count is declared with a `resources:<name>:<n>` tag.
- `msix_package_store` is set in `.bazelrc`.

## Devices

- A test that needs a device the machine may lack is incompatible until the machine declares the device with build flags.
- The declared device is an input of the test. The test fails when it finds another device.
- Its rule behaviour is also proven by a unit, analysis or in-graph fixture test that needs no device.
- An Android emulator is declared with `--@rules_dx//android:emulator_serial=<serial>`. A test that needs it reads the serial from `//android:declared_emulator` and is incompatible under `//android:emulator_undeclared`.
- An iOS simulator runtime is declared with `--@rules_dx//apple:simulator_runtime=<version>`. A test that needs it reads the runtime and the Xcode version from `//apple:declared_simulator`, is incompatible under `//apple:simulator_undeclared`, and installs into the booted host template simulator, then uninstalls.
- A device test carries a `resources:<device>:1` tag. The root `.bazelrc` sets `--local_resources=<device>=<n>`.

## Test kinds

A test is the first of four kinds that can prove the behaviour.

Kind | What it is | Allowed when
--- | --- | ---
Unit | A `rust_test`, or a Starlark unit test over pure functions. | The behaviour is a function of its arguments or of declared files.
Analysis | A Starlark analysis test over providers, actions and failures. | The behaviour is what a rule declares: providers, action arguments, inputs, outputs or an analysis error.
In-graph fixture | A test that depends on real fixture targets in this workspace and checks their built outputs. | The behaviour needs an action to run.
Nested | A test that runs a second Bazel in a consumer workspace. | No other kind can prove the same thing.

- A fixture is a library, binary or file target, or a conformance subject.
- A fixture whose test proves a property of a test rule is a test target.

## Nested Bazel

- Every test that needs Bazel uses the one shared harness in `tools/testing/nested`.
- The nested build is offline.
- Every repository the nested build reads is a declared input of the test.

## Speed

- The target is under 1 second per test.
- A unit, analysis or in-graph fixture test starts no Bazel server.

## Expected failures

- A target that must fail is a `testonly` non-test executable such as `starlark_binary`.
- A passing test runs that executable from runfiles and asserts its exit code and output.
- An analysis failure is asserted with `failure_test` on the non-test target.
- A language test that must fail is a conformance subject.
- A compile that must fail is a `manual` target in a `compile_failures_test` from `//tools/testing/hermetic:compile_log.bzl`. The test runs the failing action itself and checks its exit code and message.

## Conformance

- Every directory with a `lang.json` calls `dx_conformance_suite` from `//tools/testing/conformance:defs.bzl` once, in `<lang>/tests/conformance/BUILD.bazel`.
- The package declares fixtures: files and targets of the `lang.json` `entry_points`. The suite declares every test and holds every assertion.

Test | Passes when
--- | ---
`build_test` | The fixture binary prints the expected line and exits 0.
`pass_test` | The passing subject test, built without `collect_code_coverage` so that it runs the same under `bazel coverage`, exits 0.
`fail_test` | The failing subject test, built the same way, exits non-zero and names its failing case.
`coverage_test` | The passing subject test, built with `collect_code_coverage`, writes LCOV with a hit on the fixture library.
`coverage_off_test` | The passing subject test, built without `collect_code_coverage` under the coverage environment, reports no fixture library hit. It follows `coverage_test`'s pending and `not_applicable` entries.
`lint_test` | The lint aspect reports nothing on the clean fixture.
`lint_error_test` | The lint aspect reports the expected rule, file and line on the dirty fixture.
`format_test` | The format aspect reports nothing on the clean fixture.
`format_error_test` | The format aspect reports the unformatted fixture file.
`lock_test` | The fixture binary imports a package pinned by the checked-in lockfile. The lock check rejects a lockfile without it.
`cross_test` | The fixture binary, built for another platform of the language, has that platform's object format, OS and CPU. For an `.msix` package, the manifest's `ProcessorArchitecture` names that CPU and the packed executable has that format and CPU.
`runfiles_test` | The fixture binary reads a `data` file through the language's runfiles library and prints it. With a `tree_only` reason, the manifest-only run must fail instead of pass, except on Windows, where the launcher finds its own runfiles directory.

- A subject test is a fixture declared with the suite's `subject_rule`: a `lang.json` `entry_points` name that declares a test target. It carries the `manual` tag, so only the suite tests that run it build it.
- A language without one lists `pass_test`, `fail_test` and `coverage_test` in `not_applicable`.
- A suite test is an in-graph fixture test with `size = "small"` that runs a subject from runfiles with Bazel's test environment.
- A suite test is a `native_test` over a shared runner (`:runner`, `:cross_runner`). It passes `--ignored --exact` and `CASE_FILTER` from `tools/testing/conformance/defs.bzl`, so it runs only the runner's ignored `conformance_case`. Each runner's `case_filter_names_conformance_case` test fails if `CASE_FILTER` does not name that function.
- `lang.json` `platforms` is never empty. A suite test runs on each of them and is incompatible on any other.
- The suite's `not_applicable` maps a test, or a test and platform, to a reason. Nothing else omits a suite test.
- `tools/testing/conformance/pending.bzl` holds a `<lang> <test> <platform>` line per suite test that does not pass yet; `*` is every `lang.json` platform. Such a test is incompatible on that platform. The list only shrinks. A language without a suite has a `*` line for each test; its manifest rows are `pending`.
- The suite declares `:manifest`, compatible on every platform, with no dependency on a suite test. It records the label, the reason or `pending` of each test on each platform.
- `//tools/testing/conformance:manifest` depends on the `:manifest` of every language in `core/modules/langs.bzl`. A language without a suite fails its build.
- `docs/support-matrix.md` takes each suite test cell from the manifest.

## Wrapper upstream

- A public test wrapper is the test. Its private `<name>_upstream` target is the executable the wrapper runs.
- `native_test` has no `<name>_upstream` target. Its `upstream` is its `src`: an executable target, or a single executable file.
- `DX_UPSTREAM_TAG` in `core/wrapper.bzl` is `manual`. `dx_upstream_tags` is its only writer.
- Every private upstream target carries `DX_UPSTREAM_TAG`. Nothing else does.
- Expected-tag data names the upstream tag as `DX_UPSTREAM_TAG`, never as a string.
- A tag-forwarding probe uses a tag that is not banned.

## Bench and fuzz

- A bench target is a test tagged `dx-bench`. It runs a bounded run that fits its size.
- `dx bench` runs the same test and reads its `dx-bench.json`.
- A fuzz target is a `testonly` binary tagged `dx-fuzz`. `dx fuzz` runs its `<name>_run` runner for a time budget.
- No bench or fuzz macro adds `manual` to a target it declares.

- A workflow `run:` script holds no logic a test must run; gate logic is a GitHub expression or a Rust binary.

## Duplicates

- A test that proves what another test already proves is deleted.
- A test that cannot fail is deleted.

## Guard

- `docs/design/test-guards.md` holds the rules of the guards that check these rules.
