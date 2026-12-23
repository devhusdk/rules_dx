# Binaries from sources with a main

Verifies that each `.kt` source with a main stays in the library and gets its own `kotlin_binary`, which only names the class.

| Directory | Case |
| --- | --- |
| `alone` | The only source has a main. |
| `app` | A source has the library's name, so its binary is `app_bin`. |
| `tools` | Two mains, one of which uses a library of another directory. |
| `existing` | Handwritten binaries stay as they are. One with `srcs` keeps its source out of the library, and one that names a class gets no second binary, even when it is a `java_binary`. |
| `removed` | A deleted source takes its generated binary with it, and a handwritten one stays. |
| `classes` | The main is in a file with `@file:JvmName`, a companion object, an object, and a file whose name is no class name. |
