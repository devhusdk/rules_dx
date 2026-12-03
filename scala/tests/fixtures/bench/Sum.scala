package bench

import org.openjdk.jmh.annotations.Benchmark

class Sum {
  @Benchmark
  def sum(): Long = {
    (0 until 1000).foldLeft(0L)((total, i) => total + i)
  }
}
