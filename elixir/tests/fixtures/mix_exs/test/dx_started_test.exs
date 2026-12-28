defmodule DxStartedTest do
  use ExUnit.Case

  test "the application that mix.exs declares is started with its environment" do
    assert Agent.get(DxStarted, & &1) == :up
    assert Application.fetch_env!(:dx_started, :greeting) == "hi"
    assert :logger in Application.spec(:dx_started, :applications)
  end

  test "the code reads the Mix project while it compiles" do
    assert DxStarted.Version.version() == "1.0.0"
  end

  test "the tests see the sources and the build directory where Mix puts them" do
    assert File.regular?("lib/dx_started.ex")

    assert Application.app_dir(:dx_started) ==
             Path.expand("_build/test/lib/dx_started")
  end
end
