# Shared Rust task board

This example shows you how one Rust code base ships to many platforms with rules_dx.

One Rust task board runs as a native CLI, a browser app, a WASI module,
an Android NativeActivity, a macOS CLI, an iOS simulator app, and an
iOS XCFramework. Every output loads the same board and asset files,
applies the same commands, and prints the same replies.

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
dx run //examples/shared-rust:serve
dx test //examples/shared-rust:wasi_test
```

For Android, start an emulator as `emulator-5554` on a Linux x86_64 host, then
install, start and follow the app:

```sh
dx run //examples/shared-rust:install //examples/shared-rust:start
dx run //examples/shared-rust:log
```

For Apple, build the same core into a macOS CLI and an XCFramework:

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
