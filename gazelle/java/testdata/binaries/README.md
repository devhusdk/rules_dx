# Binaries from sources with a main

Verifies that each `.java` source with a main gets its own `java_binary`.

| Directory | Case |
| --- | --- |
| `alone` | A main without a library. |
| `app` | A main next to a library, whose file has the library's name, so the binary is `app_bin`. |
| `tools` | Two mains, one of which uses a library of another directory. |
| `existing` | Handwritten binaries keep their names and attributes. Generation adds the dependencies it finds, but not the library of the directory, and accepts an import it cannot resolve. |
| `removed` | A deleted main takes its generated binary with it, and handwritten ones stay. |
| `demoted` | A source that lost its main goes back to the library. |
| `nested` | The main is in a nested class, so `main_class` names that class. |
