# Run

Use `dx run` to build a program in your workspace and start it.

```sh
dx run //app:server
dx run //app:server -- --port 8080
dx run
dx run app
dx run --release //app:server
dx run //db:migrate //app:server
dx run --bazel-option=--local_resources=cpu=4 //app:server
```

Everything after `--` goes to your program.

## Usage

```text
dx run [--offline] [--platform <name>] [--debug|--release] [--timings] [--bazel-option <token>]... [scope ...] [-- app-args ...]
```

## Flags

| Flag                                                                                   | What it does                                                             |
| -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| `--offline`                                                                            | Downloads nothing for the build. Your program can still use the network. |
| `--platform <name>`                                                                    | Builds for another [platform](build.md#platforms) your machine can run.  |
| `--debug`, `--release`                                                                 | Picks the [build mode](build.md#build-modes).                            |
| `--timings`                                                                            | Prints [where the build time went](build.md#timings).                    |
| `--bazel-option <token>`                                                               | Passes one Bazel option to the build and run. Repeatable.                |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                   |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                  |

`dx run` never publishes. Use [`dx deploy`](deploy.md) for that.

## Scopes

A label, pattern, file or directory. See [Scope defaults](scope-defaults.md).

- With no scope, dx runs the only program in the workspace. With several it fails with `pass one of: ...`.
- A test counts as a program. If the only program is a test, dx runs it and says so.
- A file or directory must come to exactly one program.
- Directories, patterns and no scope skip `manual` programs. Name one by its label.

## Run several programs

```sh
dx run //db:migrate //app:server
```

dx builds them all, then runs them one after another, each with the arguments after `--`. The first failure stops the rest. Programs that don't fit this platform are skipped (`invalid_scope` if none fits).

## Run a phone app

`dx run` installs an Android or iOS app and opens it, starting an emulator or simulator if none runs. iOS needs a Mac with Xcode and runs on a simulator only.

```sh
dx run //app:ledger
dx run //app:ledger -- --device "iPhone 16" --log
dx run //app:ledger -- --log -- --demo-data
```

The flags go after `--`; a second `--` passes arguments to an iOS app.

| Flag                | What it does                                                    |
| ------------------- | --------------------------------------------------------------- |
| `--device <name>`   | Android serial or emulator name, or iOS simulator name or UDID. |
| `--log`             | Follows the app's log until Ctrl-C.                             |
| `--no-install`      | Opens the copy already on the device.                           |
| `--no-open`         | Installs only.                                                  |
| `--activity <name>` | Android only. Opens this activity instead of the launcher one.  |
| `--dump-log`        | Android only. Prints the device log and exits.                  |

A phone app exits `0` when installed and open, `1` if the device refused it or didn't start in time, `2` for a wrong flag or device choice, `127` without `adb`, Xcode or a device, and otherwise with `adb`'s or `simctl`'s code.

## Output

Your program writes to your terminal. A failed build shows Bazel's compiler errors, without [`dx build`](build.md#output)'s summary lines, and a failed program prints `dx: <label> exited <code>`.

JSON has an `operation` event per program and, on failure, an error such as `bazel_failed` or `application_failed` with `exit_code`. There are no reports.

## Exit codes

| Code                  | Meaning                                                                                                              |
| --------------------- | -------------------------------------------------------------------------------------------------------------------- |
| `0`                   | Every program exited `0`.                                                                                            |
| `1`                   | dx could not start the build or the program.                                                                         |
| `2`                   | A usage or scope error, no program in the scope, or several for a file or directory.                                 |
| `36`                  | dx could not read a path in the scope, or create its temporary directory or the directory for the `--timings` trace. |
| Bazel's code          | The build failed.                                                                                                    |
| The program's code    | The first program that exited nonzero.                                                                               |
| `128` plus the signal | A signal stopped the program or dx.                                                                                  |

See [Exit codes](README.md#exit-codes) for the codes every command shares. Ctrl-C, `SIGTERM` and `SIGHUP` reach your program too; see [Stop a build](build.md#stop-a-build). `dx run` works in CI.
