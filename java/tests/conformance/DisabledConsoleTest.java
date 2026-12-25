package conformance;

import static org.junit.jupiter.api.Assertions.fail;

import org.junit.jupiter.api.Disabled;
import org.junit.jupiter.api.Test;

/** Has one test, which does not run. */
final class DisabledConsoleTest {
  @Test
  @Disabled("registered, but skipped at runtime")
  void isSkipped() {
    fail("a disabled test ran");
  }
}
