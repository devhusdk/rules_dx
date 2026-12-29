defmodule FilteredTest do
  use ExUnit.Case

  test "passing_case" do
    assert Greet.greet("world") == "hello world"
  end

  test "failing_case" do
    assert Greet.greet("world") == "goodbye world"
  end
end
