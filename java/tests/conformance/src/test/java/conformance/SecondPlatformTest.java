package conformance;

import static org.junit.jupiter.api.Assertions.assertEquals;

import org.junit.jupiter.api.Test;

/** The SecondPlatformTest fixture, which fails on purpose. */
final class SecondPlatformTest {
  @Test
  void greets() {
    assertEquals("goodbye world", Greet.greet(Names.WORLD));
  }
}
