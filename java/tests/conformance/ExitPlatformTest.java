package conformance;

import static org.junit.jupiter.api.Assertions.assertEquals;

import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.Test;

/** The ExitPlatformTest fixture, which ends the JVM after a failure when asked to. */
final class ExitPlatformTest {
  /** Ends the JVM as a program does that a test calls. */
  public static void main(String[] args) {
    if (System.getenv("EXIT_EARLY") != null) {
      System.exit(0);
    }
  }

  @AfterAll
  static void callsMain() {
    main(new String[0]);
  }

  @Test
  void failingCase() {
    assertEquals(null, System.getenv("EXIT_EARLY"));
    assertEquals("hello world", Greet.greet("world"));
  }
}
