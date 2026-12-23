# Binaries from sources with a main

Verifies that each `.cs` source with a main gets its own `csharp_binary`.

| Directory | Case |
| --- | --- |
| `alone` | A main without a library. |
| `app` | A main next to a library, with the library's name, so the binary is `app_bin`. |
| `tools` | Two mains, one of which uses a library of another directory. |
| `existing` | Handwritten binaries keep their names and attributes. Generation adds the dependencies it finds, but not the library of the directory. |
| `removed` | A deleted main takes its generated binary with it, and handwritten ones stay. |
| `statements` | Top-level statements count as a main. |
| `folded` | A main whose name differs from the library's only in case, so the binary is `Folded_bin`. |
| `partial` | One part of a partial type says `public`, so the main can use the members of every part. |
| `tested` | A test that uses the library but not the main. |
