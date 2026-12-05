// Java test whose test_class comes from the target name.
package hello;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

/** Tests for inferred. */
public class InferredTest {
  /** Test case: test hello. */
  @Test
  public void hello() {
    assertEquals("hello world", Hello.hello("world"));
  }
}
