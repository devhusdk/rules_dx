// Seed Java test run by a java_test with no srcs of its own.
package no_srcs;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

/** The TestSuite fixture. */
public class TestSuite {
  /** Test case: test answer. */
  @Test
  public void answer() {
    assertEquals(42, Impl.answer());
  }
}
