# Mains that need more than the public library

Verifies that generation stops, and names the code to change, when a main or a
test needs code that lands in another assembly.

| Directory | Case |
| --- | --- |
| `function` | The main calls a `let internal` function of a public module. |
| `nested` | The main uses an indented `type internal` of a public module. |
| `tested` | A test opens the module of the main's file. |
