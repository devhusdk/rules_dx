package demo;

import org.openjdk.jmh.annotations.Benchmark;

public class GreetingBenchmark {
  @Benchmark
  public String greet() {
    return Greeting.of("you");
  }
}
