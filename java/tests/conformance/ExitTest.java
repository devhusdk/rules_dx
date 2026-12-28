package conformance;

import org.junit.Test;

/** The ExitTest fixture, which ends the JVM inside a JUnit 4 test when asked to. */
public final class ExitTest {
  /** Ends the JVM before the suite ends. */
  @Test
  public void exitsBeforeTheSuiteEnds() {
    if (System.getenv("EXIT_EARLY") != null) {
      System.exit(0);
    }
  }
}
