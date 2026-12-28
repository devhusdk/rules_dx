package conformance;

import static org.junit.jupiter.api.Assertions.assertEquals;

import org.junit.jupiter.api.Test;

/** The FirstPlatformTest fixture, which passes. */
final class FirstPlatformTest {
  @Test
  void greets() {
    assertEquals("hello world", Greet.greet(Names.WORLD));
  }
}
