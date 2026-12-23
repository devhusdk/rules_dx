# Binaries from sources with a main

Verifies that each `.cc` source with a main gets its own `cc_binary`.

| Directory | Case |
| --- | --- |
| `alone` | A main without a library. |
| `app` | A main next to a library, with the library's name, so the binary is `app_bin`. |
| `tools` | Two mains, one of which uses a library of another directory. |
| `existing` | Handwritten binaries keep their names and attributes. Generation adds the dependencies it finds, but not the library of the directory, and accepts an import it cannot resolve. |
| `removed` | A deleted main takes its generated binary with it, and handwritten ones stay. |
| `unseen` | Binaries whose main Gazelle cannot see keep their source. |
| `conditional` | A main inside `#if` or `#ifdef` leaves its source in the library. An include guard does not count. |
| `android` | A second run. The generated Android attributes are not edits, so the binary gets the new library, and the one whose file is gone is removed. |
| `macro` | A handwritten binary whose main comes from a macro stays. |
| `window` | A Qt include makes the binary a `qt_cc_binary`. |
