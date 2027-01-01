package bench;

import org.openjdk.jmh.annotations.Benchmark;

public class EmptyCatch {
  @Benchmark
  public int parse() {
    int value = 0;
    try {
      value = Integer.parseInt("1");
    } catch (final NumberFormatException e) {
    }
    return value;
  }
}
