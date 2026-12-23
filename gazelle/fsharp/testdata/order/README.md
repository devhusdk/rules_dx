# Ordered F# Generation

Verifies F# compile order: `srcs` emit dependencies first with an
alphabetical tie-break. `A.fs` calls `B.Value()` and `B.fs` calls
`C.Value()`, so the golden lists `C.fs`, `B.fs`, `A.fs` even though
alphabetical is `A.fs`, `B.fs`, `C.fs`.

`pkg/regenerate` already has a BUILD file and gets `C.fs`, which `B.fs`
needs: the new source goes before `B.fs`, and the genrule output
`BuildInfo.fs` stays where it was.
