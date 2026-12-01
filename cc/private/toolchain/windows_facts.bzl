"""The facts the cc_windows extension records."""

def windows_facts(msvc_runtime):
    """Returns the facts to record: none when the pins already fix the installer manifest."""
    return {} if msvc_runtime.reproducible else msvc_runtime.facts
