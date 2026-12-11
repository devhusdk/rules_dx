# Platform Selects

Verifies that hand-written `on_windows(...)` selects in `srcs` and `deps` survive generation. `app`
reaches a `cfg(not(windows))` crate whose `crate_name` differs from its target name, and picks a
`cfg`-gated module file per platform.
