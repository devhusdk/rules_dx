# Test budget design

Every test call follows these rules.

## Budget

- The test macros default `size` to `small`. A test call sets `size` only for another value, or when its rule has no such default.
- The budget is `size = "small"` with no `timeout`.
- No test sets `flaky = True`.
- `test --test_verbose_timeout_warnings` in `.dx/bazelrc` warns when a test runs far under or over its declared size.
