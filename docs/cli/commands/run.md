# Run

Use `dx run` to build a program in your workspace and start it.

```sh
dx run //app:server
```

`//app:server` is a label: the target `server` in the package `app`. A target is one thing Bazel can build or run. A package is a directory with a `BUILD.bazel` file.

Put the program's own arguments after `--`:

```sh
dx run //app:server -- --port 8080
```

More examples:

```sh
dx run
dx run app
dx run --release //app:server
dx run //db:migrate //app:server
dx run --bazel-option=--local_resources=cpu=4 //app:server
```

## Usage

```text
dx run [--offline] [--platform <name>] [--debug|--release] [--timings] [--bazel-option <token>]... [scope ...] [-- app-args ...]
```

## Flags

| Flag                                                                                   | What it does                                                                                                            |
| -------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `--offline`                                                                            | Downloads nothing for the build. Uses only what [`dx fetch`](fetch.md) fetched. Your program can still use the network. |
| `--platform <name>`                                                                    | Builds for this [platform](build.md#platforms). Your machine must be able to run the program.                           |
| `--debug`                                                                              | Compiles with the `dx_build_debug` [build mode](build.md#build-modes).                                                  |
| `--release`                                                                            | Compiles with the `dx_build_release` [build mode](build.md#build-modes).                                                |
| `--timings`                                                                            | Prints [where the build time went](build.md#timings).                                                                   |
| `--bazel-option <token>`                                                               | Passes one Bazel option to the build and the run. Repeatable.                                                           |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                                                                  |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                                                                 |

`dx run` never publishes. An apply flag is a usage error. To publish, use [`dx deploy`](deploy.md).

## Scopes

A scope is a label, a pattern, a file or a directory. A pattern such as `//tools/...` means every target in the directory `tools` and below it. `//tools:all` means every target in `tools` alone.
Directories, patterns and a run with no scope skip programs tagged `manual`, as `bazel build` does. Name one by its label to run it.

- With no scope, dx runs the only program in the workspace. If there are several, it fails with `pass one of: ...` and lists up to 10.
- When that only program is a test, dx runs it and prints `dx: this workspace has no program to run, only the test <label>: running it`. In JSON this is an `only_test_runs` notice.
- A test counts as a program too. In a folder with one program and its tests, name the program by its label.
- Labels and patterns run in the order you give.
- With a file or directory, the scope must come to exactly one program.

See [Scope defaults](scope-defaults.md).

## Run several programs

```sh
dx run //db:migrate //app:server
```

dx builds all of them first, then runs them one after another. The arguments after `--` go to each. The first program that exits nonzero stops the rest, and `dx run` exits with its code.

dx skips the programs that do not fit this platform and prints `dx: skipped <label>: incompatible with this platform`. If none fits, it fails with `invalid_scope`. When you run a single program, Bazel reports the problem instead.

## Run a phone app

`dx run` installs an Android or iOS app on a device and opens it:

```sh
dx run //app:ledger
dx run //app:ledger -- --device "iPhone 16" --log
```

It uses the emulator or simulator that is already running. If none is running, it starts one. iOS apps run on a Mac with Xcode, on a simulator only.

Put these flags after `--`:

| Flag                | What it does                                                                                                            |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `--device <name>`   | Runs on this device: the serial of an Android device, the name of an emulator, or the name or UDID of an iOS simulator. |
| `--log`             | Follows the app's log until you press Ctrl-C.                                                                           |
| `--no-install`      | Opens the copy of the app that is already on the device.                                                                |
| `--no-open`         | Installs the app and does not open it.                                                                                  |
| `--activity <name>` | Android only. Opens this activity instead of the one the home screen opens.                                             |
| `--dump-log`        | Android only. Prints the device log so far and exits, without touching the app.                                         |

To pass arguments to an iOS app itself, add a second `--`:

```sh
dx run //app:ledger -- --log -- --demo-data
```

A phone app exits with:

| Code         | Meaning                                                                    |
| ------------ | -------------------------------------------------------------------------- |
| `0`          | The app is installed and open.                                             |
| `1`          | The device refused the app, or did not start in time.                      |
| `2`          | A wrong flag, no device with that name, or several devices to choose from. |
| `127`        | No `adb`, no Xcode, or no device, emulator or simulator to use.            |
| Another code | The code of `adb` or `simctl`.                                             |

## Output

Your program writes to your terminal. When the build fails, Bazel prints the compiler errors on stderr. dx does not add the failure and summary lines of [`dx build`](build.md#output). When a program fails, dx prints `dx: <label> exited <code>` on stderr.

JSON emits `command_started`, an `operation` event for each program, and `command_finished`:

- A failed build adds an error such as `bazel_failed`, with Bazel's exit code in `exit_code`. The compiler errors are only on stderr. There are no `build_failure` events, and `command_finished` has no `actions`.
- A program that fails adds an `application_failed` error, with its exit code in `exit_code`.
- Each skipped program adds a `targets_skipped` notice.

## Reports

`dx run` writes no reports.

## Exit codes

| Code                  | Meaning                                                                                                                                      |
| --------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`                   | Every program exited `0`.                                                                                                                    |
| `1`                   | dx could not start the build or the program.                                                                                                 |
| `2`                   | A usage or scope error, no program in the scope, or several for a file or directory.                                                         |
| `36`                  | dx could not read a path in the scope, or create its temporary directory or the directory for the `--timings` trace.                         |
| Bazel's code          | The build failed.                                                                                                                            |
| The program's code    | The first program that exited nonzero. Text output then ends with `dx: <label> exited <code>` on stderr, and JSON adds `application_failed`. |
| `128` plus the signal | A signal stopped the program or dx.                                                                                                          |

See [Exit codes](README.md#exit-codes) for the codes every command shares.

## Stop a program

Ctrl-C, `SIGTERM` and `SIGHUP` go to the program too. See [Stop a build](build.md#stop-a-build).

`dx run` also works in CI.
