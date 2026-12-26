"""The elixir_library rule."""

load("//core:wrapper.bzl", "dx_source_library")

visibility("private")

elixir_library = dx_source_library("elixir", ["ex", "exs"], "Elixir")
