"""Entry point whose click dependency is deliberately undeclared."""

import click  # ty: ignore[import-not-found]

click.echo("unreachable")
