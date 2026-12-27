package conformance;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.fail;

import org.junit.jupiter.api.Test;

/** Has one test that the filter of its target leaves out. */
final class FilteredPlatformTest {
  @Test
  void passes() {
    assertEquals("hello world", Greet.greet("world"));
  }

  @Test
  void isLeftOut() {
    fail("a test outside the filter ran");
  }
}
