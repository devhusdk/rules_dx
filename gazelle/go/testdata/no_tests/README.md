# Go Test Files Without A Test

Verifies that a package gets a `go_test` only when one of its test files has a test.

- `helpers`: `helpers_test.go` has a helper and `TestMain`, so the package gets no `go_test`.
- `emptied`: the last test is gone, so its `go_test` goes too.
- `mixed`: `fuzz_test.go` has a fuzz test. The `go_test` lists the helper file as well.
