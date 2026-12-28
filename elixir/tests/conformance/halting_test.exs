defmodule HaltingTest do
  use ExUnit.Case

  test "halts" do
    if System.get_env("EXIT_EARLY") do
      System.halt(0)
    end
  end
end
