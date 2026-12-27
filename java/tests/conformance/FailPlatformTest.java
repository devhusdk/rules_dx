package conformance;

import static org.junit.jupiter.api.Assertions.assertEquals;

import org.junit.jupiter.api.Test;

/** The FailPlatformTest fixture, which fails on purpose. */
final class FailPlatformTest {
  @Test
  void failingCase() {
    assertEquals("goodbye world", Greet.greet("world"));
  }
}
