package greet;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

/** Tests for greet. */
public class GreetTest {
  /** Test case: test greet. */
  @Test
  public void greet() {
    assertEquals("hello world", Greet.greet("world"));
  }

  /** Test case: test suffix. */
  @Test
  public void suffix() {
    assertEquals(" world", Helper.suffix());
  }

  /** Test case: test guava join. */
  @Test
  public void guavaJoin() {
    assertEquals("hello,world", Guava.join());
  }
}
