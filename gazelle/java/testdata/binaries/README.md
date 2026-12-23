# Binaries from sources with a main

Verifies that each `.java` source with a main stays in the library and gets its own `java_binary`, which only names the class.

| Directory | Case |
| --- | --- |
| `alone` | The only source has a main. |
| `app` | A source has the library's name, so its binary is `app_bin`. |
| `tools` | Two mains, one of which calls the other and a library of another directory. |
| `existing` | Handwritten binaries stay as they are. One with `srcs` keeps its source out of the library, and one that names a class gets no second binary. |
| `removed` | A deleted source takes its generated binary with it, and a handwritten one stays. |
| `unseen` | A binary whose main is inherited keeps its source. |
| `nested` | The main is in a nested class, so `main_class` names that class. |
| `instance` | A compact source file with an instance `main`. |
