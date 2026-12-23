# Go import path without a go.mod

A `go_library` with no `go.mod` above it keeps the `importpath` it has, also when
the library takes the generated name, and other packages resolve imports to it.
