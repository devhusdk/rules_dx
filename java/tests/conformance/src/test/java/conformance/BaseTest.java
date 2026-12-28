package conformance;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

/** The BaseTest fixture, which holds a test for its subclasses. */
public abstract class BaseTest {
  /** Returns the greeting to expect. */
  protected abstract String expected();

  /** Compares the greeting. */
  @Test
  public void greets() {
    assertEquals(expected(), Greet.greet(Names.WORLD));
  }
}
