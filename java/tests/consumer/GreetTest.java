package consumer;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

/** Checks the consumer Greet fixture. */
public class GreetTest {
  /** Checks the greeting of one name. */
  @Test
  public void greets() {
    assertEquals("hello world", Greet.greet("world"));
  }
}
