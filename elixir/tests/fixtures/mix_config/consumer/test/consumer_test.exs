defmodule ConsumerTest do
  use ExUnit.Case

  test "sees its dependency as compiled and configured for tests" do
    assert {Consumer.seen(), Settings.running()} == {"test", "test"}
  end
end
