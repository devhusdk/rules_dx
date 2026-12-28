defmodule ParallelTest do
  use ExUnit.Case, async: true

  @doubled Kernel.ParallelCompiler.pmap([1, 2], &(&1 * 2))

  test "a test module can use the parallel compiler in its body" do
    assert @doubled == [2, 4]
  end
end
