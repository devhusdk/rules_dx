"""Public PowerShell API."""

load(
    "//powershell/private:defs.bzl",
    _powershell_bench = "powershell_bench",
    _powershell_binary = "powershell_binary",
    _powershell_library = "powershell_library",
    _powershell_source_library = "powershell_source_library",
    _powershell_test = "powershell_test",
)

powershell_bench = _powershell_bench
powershell_binary = _powershell_binary
powershell_library = _powershell_library
powershell_source_library = _powershell_source_library
powershell_test = _powershell_test
