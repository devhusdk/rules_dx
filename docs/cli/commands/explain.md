# `dx explain`

Use `dx explain` to find out what a dx error means and what to run next.

```sh
dx explain lock_stale
dx explain
```

When a command fails, dx prints `dx: `, the error code and what went wrong. Pass that code to `dx explain`. With `--output json`, the `error` event has `code`, `cause`, `message`, `next` and, when known, `path` and `line`.

Without a code, you get every code with a short summary. It works outside a workspace and runs no Bazel. [Error codes](https://devhusdk.github.io/rules_dx/docs/error-codes.html) has them all on one page.

## Usage

```text
dx explain [<code>]
```

## Flags

`dx explain` has no flags of its own. It takes the [global flags](README.md#global-flags). `--output` is a usage error, and `DX_OUTPUT=json` falls back to text.

## Scopes

None. `dx explain` takes one code. [Shell completion](completion.md) offers the codes.

## Output

Text only, no reports. For one code you get what went wrong, why, what dx did about it and a `next:` line with the step to take.

## Exit codes

| Code  | Meaning                                                                          |
| ----- | -------------------------------------------------------------------------------- |
| `0`   | Success.                                                                         |
| `1`   | stdout could not be written.                                                     |
| `2`   | Unknown code, more than one code, a rejected flag, or an invalid `DX_` variable. |
| `36`  | dx could not create its temporary or profile directory.                          |
| `141` | stdout closed early.                                                             |
