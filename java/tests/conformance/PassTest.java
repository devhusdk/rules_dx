package conformance;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

/** The PassTest fixture, which passes. */
public final class PassTest {
  /** Compares against the right greeting. */
  @Test
  public void passingCase() {
    assertEquals("hello world", Greet.greet("world"));
  }
}
