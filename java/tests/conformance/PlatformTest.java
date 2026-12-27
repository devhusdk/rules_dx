package conformance;

import static org.junit.jupiter.api.Assertions.assertEquals;

import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Nested;
import org.junit.jupiter.api.Test;

/** Runs without arguments, because its target names the runner. */
final class PlatformTest {
  @Test
  void greets() {
    assertEquals("hello world", Greet.greet("world"));
  }

  /** The launcher runs the tests of a nested class too. */
  @Nested
  @DisplayName("a nested class")
  final class Inner {
    @Test
    void greets() {
      assertEquals("hello nest", Greet.greet("nest"));
    }
  }
}
