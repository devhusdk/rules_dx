defmodule DxGeneratedDataTest do
  use ExUnit.Case, async: true

  test "stages a generated file at its package path" do
    assert File.read!("test/generated.txt") == "generated\n"
  end
end
