# `dx explain`

Use `dx explain` to find out what a dx error means and what to run next.

```sh
dx explain lock_stale
dx explain
```

When a command fails, dx prints a line that starts with `dx: `, then the error code and what went wrong. Pass that code to `dx explain`. With `--output json`, the `error` event has the same facts: `code`, `cause`, `message` and, in `next`, the step to take. It also has `path` and `line` when dx knows where the problem is. A usage error, such as a wrong flag, shows the usage line instead of a code.

Without a code, `dx explain` lists every code with a short summary. It works outside a workspace too, and it runs no Bazel.

[Error codes](https://devhusdk.github.io/rules_dx/docs/error-codes.html) explains every code on one page, with a heading you can link to for each.

## Usage

```text
dx explain [<code>]
```

## Flags

`dx explain` has no flags of its own. It takes the [global flags](README.md#global-flags). `--output` is a usage error, and `DX_OUTPUT=json` falls back to text.

## Scopes

None. `dx explain` takes one code. [Shell completion](completion.md) offers the codes.

## Output

Text only. For one code, dx prints:

- the code and what went wrong;
- why it happens, and what dx did about it;
- a `next:` line with the step to take.

`dx explain` writes no reports.

## Exit codes

| Code  | Meaning                                                                          |
| ----- | -------------------------------------------------------------------------------- |
| `0`   | Success.                                                                         |
| `1`   | stdout could not be written.                                                     |
| `2`   | Unknown code, more than one code, a rejected flag, or an invalid `DX_` variable. |
| `36`  | dx could not create its temporary or profile directory.                          |
| `141` | stdout closed early.                                                             |
