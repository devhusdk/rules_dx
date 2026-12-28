defmodule SumBench do
  use ExUnit.Case

  test "sums a list" do
    list = Enum.to_list(1..1000)
    runs = :counters.new(1, [])

    DxBench.run(
      %{
        "count" => fn -> :counters.add(runs, 1, 1) end,
        "reduce" => fn -> Enum.reduce(list, 0, &+/2) end,
        "sum" => fn -> Enum.sum(list) end
      },
      time: 0.1,
      warmup: 0.05
    )

    assert :counters.get(runs, 1) == 1 or System.get_env("DX_BENCH") == "1"
  end
end
