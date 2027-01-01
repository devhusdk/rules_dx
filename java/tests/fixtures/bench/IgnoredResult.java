package bench;

import java.util.Locale;
import org.openjdk.jmh.annotations.Benchmark;

public class IgnoredResult {
  @Benchmark
  public String shout() {
    String text = "text";
    text.toUpperCase(Locale.ROOT);
    return text;
  }
}
