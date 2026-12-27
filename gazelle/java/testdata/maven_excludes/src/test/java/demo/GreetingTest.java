package demo;

import demo.Greeting;
import org.junit.Test;

public class GreetingTest {
  @Test
  public void greets() {
    Greeting.of("you");
  }
}
