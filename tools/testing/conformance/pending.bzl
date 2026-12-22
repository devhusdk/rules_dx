"""Suite tests that do not pass yet: one `<lang> <test> <platform|*>` line each."""

visibility("private")

PENDING = """
elixir cross_test windows_x86_64
erlang cross_test windows_x86_64
fortran cross_test *
"""
