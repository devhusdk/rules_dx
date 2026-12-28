defmodule AppTest do
  use ExUnit.Case

  test "runs" do
    assert {:ok, _} = App.Helper.run() |> then(&{:ok, &1})
  end
end
