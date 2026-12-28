package conformance;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Disabled;
import org.junit.jupiter.api.Nested;
import org.junit.jupiter.api.RepeatedTest;
import org.junit.jupiter.api.Test;

/** Has a case for each way a test ends, after something closed the standard streams. */
final class CasesPlatformTest {
  @BeforeAll
  static void closeStandardStreams() {
    System.out.close();
    System.err.close();
  }

  @Test
  void passes() {
    assertEquals("hello world", Greet.greet("world"));
  }

  @RepeatedTest(2)
  void repeats() {
    assertEquals("hello world", Greet.greet("world"));
  }

  @Test
  void fails() {
    assertEquals("goodbye world", Greet.greet("world"));
  }

  @Test
  void breaks() {
    throw new IllegalStateException("<a> & \"b\" \u0001 \uD83D\uDE00");
  }

  @Test
  @Disabled("not today")
  void isDisabled() {
    throw new IllegalStateException("a disabled test ran");
  }

  @Test
  void isAborted() {
    assumeTrue(Greet.greet("world").isEmpty(), "no greeting");
  }

  /** Turns off every test in it. */
  @Nested
  @Disabled("not here")
  final class Off {
    @Test
    void isOff() {
      throw new IllegalStateException("a test of a disabled class ran");
    }
  }

  /** Breaks before its tests start. */
  @Nested
  final class Broken {
    @BeforeAll
    static void breaks() {
      throw new IllegalStateException("no setup");
    }

    @Test
    void neverStarts() {
      throw new IllegalStateException("a test ran without its setup");
    }
  }
}
