# Binaries from sources with a main

Verifies that each `.cu` source with a main gets its own `cuda_binary`.

| Directory | Case |
| --- | --- |
| `alone` | A main without a library. |
| `app` | A main next to a library, with the library's name, so the binary is `app_bin`. |
| `tools` | Two mains, one of which uses a library of another directory. |
| `existing` | Handwritten binaries keep their names and attributes. Generation adds the dependencies it finds, but not the library of the directory. |
| `removed` | A deleted main takes its generated binary with it, and handwritten ones stay. |
| `host` | A `.cc` main keeps the name that both mains want, so the `.cu` main gets `main_bin`. |
