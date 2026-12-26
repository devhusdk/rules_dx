package checks;

import org.openjdk.jmh.annotations.Benchmark;

/** Measures the greeting. */
public class GreetBench {
  /** Greets once. */
  @Benchmark
  public String greet() {
    return Greet.greet("world");
  }
}
