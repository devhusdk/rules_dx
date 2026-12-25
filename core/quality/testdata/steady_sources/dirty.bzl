"""A module with an unused variable."""

visibility("private")

def dirty():
    """Assigns a variable that nothing reads."""
    unused = 1
