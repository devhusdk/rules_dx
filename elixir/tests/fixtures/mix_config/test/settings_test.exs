defmodule SettingsTest do
  use ExUnit.Case

  test "compiles and runs with the test environment" do
    assert {Settings.compiled(), Settings.running()} == {"test", "test"}
  end
end
