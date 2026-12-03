# tools/testing

## Rule-set fixtures

Each rule-set module `<lang>/` adds:

- `<lang>/tests/fixtures/plain/` with a `MODULE.bazel`, one `<lang>_binary` and one `<lang>_test`.
- One `nested_bazel_test` shared by php, lua and qt, with `cache`, `cache_locks` and `network = False`; each language is a case on one server, so the nested count stays 5 of 8.

## Warm budgets

`quickstart_consumer_test` and `examples/adopt-polyglot:consumer_test` restart the nested server, run `dx test //...`, then call `plain_fixture::measure_warm`. That function reads the registered toolchains from `bazel dump --skyframe=value` (zero when `dx test` ran no test, so nothing resolved a toolchain), the configurations from `bazel config` and `used-heap-size-after-gc`. On Linux, `footprint::check_warm_budget` compares those values with the `after_test` entry of `core/modules/{core,python,go,java,rust}_consumer_budget.json` (`core_budget.json` for core) and `core/modules/adopt_polyglot_budget.json`. The keys are `registered_toolchains`, `configurations`, `heap_bytes` and `toolchains_by_source` (the module or extension each registered toolchain comes from). Counts must match exactly. `heap_bytes` has 10% headroom and no floor. The go, java and rust stages run in a second `dx init` workspace with its own lock (`release_quickstart_languages`). Each stage adds that language's `tests/consumer` fixture as a package, measures, then removes the package.
