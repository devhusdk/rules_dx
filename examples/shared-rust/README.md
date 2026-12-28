# Shared Rust task board

This example shows you how one Rust code base ships to many platforms: a
native CLI, a browser app, WASI, Android, macOS and iOS, all sharing one task
board.

```sh
dx build //examples/shared-rust/...
dx test //examples/shared-rust/...
```

## Layout

| Crate or target                        | Role                                                                            |
| -------------------------------------- | ------------------------------------------------------------------------------- |
| `tasks_model`                          | Task and board parsing, title and asset checks.                                 |
| `tasks_core`                           | Board commands, summaries, and asset digests through the pinned `adler2` crate. |
| `tasks`, `tasks_wasi`                  | Native and WASI CLI: `tasks [--asset=PATH]... BOARD [COMMAND]...`.              |
| `shared_tasks`                         | Browser `rust_wasm_bindgen_binary` with the `wasm-bindgen` interface.           |
| `tasks_ffi`, `tasks_interface`         | C interface (`ffi/tasks.h`) over the same core.                                 |
| `tasks_activity`, `tasks_apk`          | Android NativeActivity and APK.                                                 |
| `assets/board.txt`, `assets/notes.txt` | Resources every output loads.                                                   |

Commands are `add TITLE`, `done ID`, `reopen ID`, `attach ID ASSET`, and
`remove ID`. Replies are `ok:<event>` or `err:<kind>`. The CLI exits 0 on
success, 1 when a command is rejected, and 2 for a usage error, an
unreadable or invalid board, or a missing asset.

## Run

```sh
dx run //examples/shared-rust:tasks -- \
  --asset=$PWD/examples/shared-rust/assets/notes.txt \
  $PWD/examples/shared-rust/assets/board.txt "add Ship it" "done 2"
dx run //examples/shared-rust:server
dx test //examples/shared-rust:wasi_test
```

For Android, connect a device or start an emulator, then install the app, open
it and follow its log:

```sh
dx run //examples/shared-rust:tasks_apk -- --log
```

On a Mac, build the same core into a macOS CLI and an XCFramework (other
machines skip it):

```sh
dx test //apple/tests/fixtures/shared_core:core_build_test
```

## Deploy

```sh
dx deploy //examples/shared-rust:tasks_deploy
```

`tasks_deploy` is an `archive_deploy` of `tasks`. It checks the tarball
against its checksum and copies both into the workspace root.

More checks, an independent consumer and the APK inspections are in [rust/tests/fixtures/shared_rust_checks](../../rust/tests/fixtures/shared_rust_checks/README.md).
