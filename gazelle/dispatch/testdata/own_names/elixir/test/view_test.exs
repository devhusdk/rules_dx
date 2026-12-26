defmodule Shop.ViewTest do
  use ExUnit.Case

  test "total" do
    assert Shop.View.total() == 2
  end
end
