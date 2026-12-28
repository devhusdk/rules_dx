# frozen_string_literal: true

numbers = (1..1000).to_a
runs = 0

DxBench.run(time: 0.2, warmup: 0.1) do |x|
  x.report("sum") { numbers.sum }
  x.report("inject") { numbers.inject(:+) }
  x.report("once") do
    runs += 1
    raise "measured without DX_BENCH" if runs > 1 && ENV["DX_BENCH"] != "1"
  end
end
