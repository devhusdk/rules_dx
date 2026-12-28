defmodule MixTest do
  use ExUnit.Case, async: true

  @env Mix.env()

  test "Mix runs in the test environment before the test files load" do
    assert {@env, Mix.env(), Mix.Project.get()} == {:test, :test, nil}
  end

  test "Mix keeps its files below the test directory" do
    tmp = Path.expand(System.fetch_env!("TEST_TMPDIR"))
    assert String.starts_with?(Path.expand(Mix.path_for(:archives)), tmp)
  end
end
