defmodule CredoConfigTest do
  use ExUnit.Case

  test "Credo can run every check the shipped config enables on the pinned Elixir" do
    {%{configs: [config]}, _} =
      Code.eval_file("../../../core/quality/configs/credo/config.exs")

    skipped =
      for {check, _} <- config.checks.enabled,
          not Version.match?(System.version(), check.elixir_version()),
          do: check

    assert skipped == []
  end
end
