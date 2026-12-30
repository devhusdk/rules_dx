"""Public Elixir API."""

load("//elixir/private:binary.bzl", _elixir_binary = "elixir_binary")
load("//elixir/private:defs.bzl", _elixir_app = "elixir_app", _elixir_bench = "elixir_bench", _elixir_escript_archive = "elixir_escript_archive", _elixir_fuzz_test = "elixir_fuzz_test", _elixir_library = "elixir_library", _elixir_test = "elixir_test")

elixir_escript_archive = _elixir_escript_archive
elixir_app = _elixir_app
elixir_binary = _elixir_binary
elixir_library = _elixir_library
elixir_test = _elixir_test
elixir_bench = _elixir_bench
elixir_fuzz_test = _elixir_fuzz_test
