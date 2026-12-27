package before.perf;

import demo.Greeting;
import org.junit.Test;

public class PerformanceTest {
  @Test
  public void greets() {
    Greeting.of("you");
  }
}
