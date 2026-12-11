# Computed sources stay

Verifies that an existing `cc_library` whose `srcs` is a `select` over external
labels is not treated as stale and is left unchanged.
