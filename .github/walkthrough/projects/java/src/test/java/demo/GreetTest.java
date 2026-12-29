package demo;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

/** Checks Greet. */
public class GreetTest {
  /** Checks the greeting of one name. */
  @Test
  public void greets() {
    assertEquals("hello world", Greet.greet("world"));
  }
}
