package conformance;

import static org.junit.Assert.assertNull;

import org.junit.Test;

/** The ExitTest fixture, which ends the JVM inside a JUnit 4 test when asked to. */
public final class ExitTest {
  /** Ends the JVM as a program does that a test calls. */
  public static void main(String[] args) {
    if (System.getenv("EXIT_EARLY") != null) {
      System.exit(0);
    }
  }

  /** Calls the program before the suite ends. */
  @Test
  public void exitsBeforeTheSuiteEnds() {
    main(new String[0]);
    assertNull(System.getenv("EXIT_EARLY"));
  }
}
