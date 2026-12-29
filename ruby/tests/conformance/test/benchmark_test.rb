# frozen_string_literal: true

require "minitest/autorun"
require "minitest/benchmark"

class BenchmarkTest < Minitest::Benchmark
  def bench_sum
    assert_equal 2, 1 + 1
  end
end
