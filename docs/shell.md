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

`scripts/names.sh` holds the function `default_name`. Run `dx generate --apply` to write the targets. A `*_test.sh` script gets a `shell_test`, another script whose first line names `bash` or `sh` gets a `shell_binary` named `<file>_bin`, and a script that others source goes into a `shell_library`. When the folder has no `BUILD.bazel`, the targets go into the one of the nearest folder above it, and their names start with the path: `scripts/greet.sh` gets `//:scripts_greet_bin`.

You can also write them yourself, with your own names. This `scripts/BUILD.bazel` names the program `greet`:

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

`dx format` and `dx lint` check the script through this target, so do not list it in a `shell_library` as well. `shellcheck` finds the scripts of `deps` with a line such as `# shellcheck source=scripts/names.sh` above the `source` line.

## Which shell runs the script

The first line of the script must name `bash` or `sh`, such as `#!/usr/bin/env bash`. Otherwise the script does not start.

- On Linux and macOS that line picks the shell of your machine. macOS has bash 3.2 in `/bin/bash`.
- On Windows the script runs in a pinned MSYS2 bash, with its programs, such as `sed` and `mktemp`, first on `PATH`. Options in the first line, such as `-e`, are kept. Bazel downloads this bash the first time you build a shell target for Windows. You do not need Git for Windows.

A script gets its own path in `$0`. Files of the same package in `deps` and `data` are beside it, so `"$(dirname "$0")/names.sh"` finds them.

On Linux and macOS a test finds only the files in its `deps` and `data`, also when it looks for them with `realpath "$0"`. On Windows, `realpath "$0"` can lead to your checkout, so use `dirname "$0"` there. A program that you start with `dx run` can also find other files in your checkout this way.

`dx coverage` reports the programs that a `shell_test` starts, not the lines of the script.
