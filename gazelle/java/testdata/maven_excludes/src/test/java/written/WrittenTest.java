package written;

import demo.Greeting;
import org.junit.Test;

public class WrittenTest {
  @Test
  public void greets() {
    Greeting.of("you");
  }
}
