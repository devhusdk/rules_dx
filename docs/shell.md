# Run and test shell scripts

This page helps you run a bash or sh script with `dx run` and use one as a test, on Linux, macOS and Windows.

## Write the targets

Put the scripts in a package:

```sh
#!/usr/bin/env bash
# scripts/greet.sh
set -euo pipefail
# shellcheck source=scripts/names.sh
source "$(dirname "$0")/names.sh"
name="$(default_name)"
echo "hello ${name} $*"
```

```sh
#!/usr/bin/env bash
# scripts/greet_test.sh
set -euo pipefail
output="$("$1" again)"
test "${output}" = "hello world again"
```

`scripts/names.sh` holds `default_name`. Let `dx generate --apply` write the
targets: `*_test.sh` becomes a `shell_test`, another script with a `bash` or
`sh` first line a `shell_binary` named `<file>_bin`, and a sourced script goes
in a `shell_library`. In a folder without a `BUILD.bazel`, they go in the one
above, with the path in the name (`//:scripts_greet_bin`).

Or write them yourself with your own names, here in `scripts/BUILD.bazel`:

```starlark
load("@rules_dx//core:defs.bzl", "shell_binary", "shell_library", "shell_test")

shell_library(
    name = "names",
    srcs = ["names.sh"],
)

shell_binary(
    name = "greet",
    srcs = ["greet.sh"],
    deps = [":names"],
)

shell_test(
    name = "greet_test",
    srcs = ["greet_test.sh"],
    args = ["$(rootpath :greet)"],
    data = [":greet"],
)
```

Then run them:

```sh
dx run //scripts:greet -- again
dx test //scripts:greet_test
dx check scripts
```

A test passes when its script exits with 0.

## Attributes

| Attribute     | What to put in it                                                                              |
| ------------- | ---------------------------------------------------------------------------------------------- |
| `srcs`        | The one script to run: `*.sh`, `*.bash` or a file without an extension.                        |
| `deps`        | The `shell_library` targets whose scripts it sources.                                          |
| `data`        | Files and programs it uses while it runs.                                                      |
| `args`, `env` | Arguments and environment variables. `$(rootpath <label>)` gives the path of a file in `data`. |

Bazel attributes such as `size`, `tags` and `timeout` work too.

`dx format` and `dx lint` check a script through its target, so don't also list
it in a `shell_library`. A `# shellcheck source=scripts/names.sh` line above
`source` lets `shellcheck` follow it.

## Which shell runs the script

The first line must name `bash` or `sh`, such as `#!/usr/bin/env bash`.

- Linux and macOS use your machine's shell (`/bin/bash` on macOS is 3.2).
- Windows uses a pinned MSYS2 bash that Bazel downloads, with `sed`, `mktemp`
  and friends on `PATH`. You don't need Git for Windows.

Find files next to your script with `"$(dirname "$0")/names.sh"`. On Windows,
avoid `realpath "$0"`, which can lead to your checkout.

`dx coverage` covers the programs a `shell_test` starts, not the script itself.
