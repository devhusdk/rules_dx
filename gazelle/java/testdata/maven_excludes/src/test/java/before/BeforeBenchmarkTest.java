package before;

import demo.Greeting;
import org.junit.Test;

public class BeforeBenchmarkTest {
  @Test
  public void greets() {
    Greeting.of("you");
  }
}
