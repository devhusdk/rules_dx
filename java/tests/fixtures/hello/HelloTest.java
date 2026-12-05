// Seed Java test; consumer of java_test.
package hello;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

/** Tests for hello. */
public class HelloTest {
  /** Test case: test hello. */
  @Test
  public void hello() {
    assertEquals("hello world", Hello.hello("world"));
  }
}
