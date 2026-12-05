package solo;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

/** Tests for pure. */
public class PureTest {
  /** Test case: test pure. */
  @Test
  public void pure() {
    assertEquals("hello world", Pure.pure("world"));
  }
}
