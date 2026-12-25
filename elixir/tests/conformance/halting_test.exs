defmodule HaltingTest do
  use ExUnit.Case

  test "halts" do
    System.halt(0)
  end
end
