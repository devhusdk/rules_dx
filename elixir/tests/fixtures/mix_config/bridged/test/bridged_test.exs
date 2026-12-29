defmodule BridgedTest do
  use ExUnit.Case

  test "sees its indirect dependency as compiled and configured for tests" do
    assert {Bridged.seen(), Settings.running()} == {"test", "test"}
  end
end
