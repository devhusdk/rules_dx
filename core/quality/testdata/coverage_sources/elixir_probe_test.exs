ExUnit.start()

defmodule ElixirProbeTest do
  use ExUnit.Case, async: true

  test "doubles the value" do
    assert ElixirProbe.double(21) == 42
  end
end
