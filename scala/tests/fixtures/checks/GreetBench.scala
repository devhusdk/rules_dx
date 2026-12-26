package checks

import org.openjdk.jmh.annotations.Benchmark

class GreetBench {
  @Benchmark
  def greet(): String = Greet.greet("world")
}
