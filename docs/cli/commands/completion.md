# `dx completion`

Use `dx completion` to get Tab completion for dx commands, flags and Bazel targets.

```sh
source <(dx completion bash)
source <(dx completion zsh)
dx completion fish | source
dx completion powershell | Out-String | Invoke-Expression
```

It prints the script for one shell, inside or outside a workspace.

## Load it in every new shell

Add the line for your shell to its startup file:

- bash: `~/.bashrc`
- zsh: `~/.zshrc`, after `compinit`
- fish: `~/.config/fish/config.fish`
- PowerShell: `$PROFILE`

Keep `dx` on your `PATH`; the script asks it for candidates as you type.

## Usage

```text
dx completion <shell>
```

`<shell>` is `bash`, `zsh`, `fish` or `powershell`.

## Flags

| Flag                                                                                   | What it does                            |
| -------------------------------------------------------------------------------------- | --------------------------------------- |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags). |

Other flags and `--` are usage errors.

## Scopes

Exactly one shell.

## Output

Text only, no reports. Completion offers commands, flags, their values, packages (`//pkg`) and targets (`//pkg:name`). Listing targets runs `bazel query`; if that takes more than about 1.5 seconds or Bazel is busy, you get package patterns only.

## Exit codes

| Code  | Meaning                                                                  |
| ----- | ------------------------------------------------------------------------ |
| `0`   | Success.                                                                 |
| `1`   | stdout could not be written.                                             |
| `2`   | Missing or unknown shell, a rejected flag, or an invalid `DX_` variable. |
| `36`  | dx could not create its temporary or profile directory.                  |
| `141` | stdout closed early.                                                     |
