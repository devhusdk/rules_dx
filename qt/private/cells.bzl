"""Qualified Qt cells as target compatibility settings."""

load("//core:cells.bzl", "compat_cases")
load("//qt/private/toolchain:pins.bzl", "CELLS", "IDENTITIES")
load("//qt/private/toolchain:repos.bzl", "qualified_cells")

visibility(["//deploy/private", "//qt/tests/..."])

def qt_consumer_identity(cell):
    """Returns the consumer_archive arch, os and min_runtime of one qualified Qt cell."""
    return IDENTITIES[cell]

_CONSUMER_CELLS = [cell for cell in qualified_cells() if IDENTITIES[cell] != None]

_BUNDLE_CELLS = [cell for cell in _CONSUMER_CELLS if CELLS[cell].needs != None]

def _cell_setting(cell):
    return Label("//qt/private/platforms:cell_" + cell)

def _on_cells(cells):
    return select(compat_cases([_cell_setting(cell) for cell in cells], "qt"))

QT_COMPATIBLE_WITH = _on_cells(sorted(CELLS))

QT_BUNDLE_COMPATIBLE_WITH = _on_cells(_BUNDLE_CELLS)

QT_CONSUMER_COMPATIBLE_WITH = _on_cells(_CONSUMER_CELLS)
