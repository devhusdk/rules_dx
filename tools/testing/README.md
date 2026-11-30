# tools/testing

## Rule-set fixtures

Each rule-set module `<lang>/` adds:

- `<lang>/tests/fixtures/plain/` with a `MODULE.bazel`, one `<lang>_binary` and one `<lang>_test`.
- `<lang>/<lang>_fixture_budget.json` with the keys `modules`, `lock_bytes`, `lock_extensions` and `external_repos`.
- A budget test that calls `dx_nested::plain_fixture::check_fixture` with the files from `plain_fixture::fixture_files`, a case that calls `plain_fixture::measure_case`, and `plain_fixture::assert_own_cc` on the `<lang>_binary`.
- One `nested_bazel_test` shared by php, lua and qt, with `cache`, `cache_locks` and `network = False`; each language is a case on one server, so the nested count stays 5 of 8.

`check_plain_consumer` expects `local_path_override` at `../../..`; a module whose root is not `<lang>/` adjusts the fixture path, not the checker. `count_modules` skips the roots named `consumer` and `rules_dx`, so the fixture's module is named `consumer`.

## Warm budgets

`quickstart_consumer_test` and `examples/adopt-polyglot:consumer_test` restart the nested server, run `dx test //...`, then call `plain_fixture::measure_warm`. That function reads the registered toolchains from `bazel dump --skyframe=value` (zero when `dx test` ran no test, so nothing resolved a toolchain), the configurations from `bazel config` and `used-heap-size-after-gc`. On Linux, `footprint::check_warm_budget` compares those values with the `after_test` entry of `core/modules/{core,python,go,java,rust}_consumer_budget.json` (`core_budget.json` for core) and `core/modules/adopt_polyglot_budget.json`. The keys are `registered_toolchains`, `configurations`, `heap_bytes` and `toolchains_by_source` (the module or extension each registered toolchain comes from). Counts must match exactly. `heap_bytes` has 10% headroom and no floor. The go, java and rust stages run in a second `dx init` workspace with its own lock (`release_quickstart_languages`), so the quickstart lock budget does not count their extensions. Each stage adds that language's `tests/consumer` fixture as a package, measures, then removes the package.
