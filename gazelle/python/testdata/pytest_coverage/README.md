# Pytest Coverage Dependency

Verifies that a pytest-runner test also depends on `coverage` where the
dependency index resolves it, and that a package without it generates no
coverage dep and no unresolved-import failure.
