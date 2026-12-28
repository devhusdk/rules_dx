defmodule DemoTest do
  use ExUnit.Case

  test "starts" do
    assert List.keymember?(Application.started_applications(), :demo, 0)
  end
end
