package checks;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

/** Tests the greeting. */
public class GreetTest {
  /** The greeting names the person. */
  @Test
  public void namesThePerson() {
    assertEquals("hello world", Greet.greet("world"));
  }
}
