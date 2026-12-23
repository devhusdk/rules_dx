# Binaries from sources with a main

Verifies that each `.zig` source with `pub fn main` gets its own `zig_binary`.

| Directory | Case |
| --- | --- |
| `alone` | A main without a library. |
| `app` | A main next to a library, with the library's name, so the binary is `app_bin`. |
| `tools` | Two mains, one of which uses a library of another directory. |
| `existing` | Handwritten binaries keep their names and attributes. Generation adds the dependencies it finds, but not the library of the directory. |
| `removed` | A deleted main takes its generated binary with it, and handwritten ones stay. |
| `siblings` | Files that only mains import go into the `srcs` of each binary, and there is no library. |
| `rooted` | A directory with `root.zig` keeps its library, and a main lists the files it imports by name. |
| `embedded` | Files that a main or its sources embed go into `extra_srcs`. |
