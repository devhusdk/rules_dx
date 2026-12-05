package conformance;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

/** The FailTest fixture, which fails on purpose. */
public final class FailTest {
  /** Compares against a wrong greeting. */
  @Test
  public void failingCase() {
    assertEquals("goodbye world", Greet.greet("world"));
  }
}
