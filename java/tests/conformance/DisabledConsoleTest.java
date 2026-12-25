package conformance;

import org.junit.jupiter.api.Disabled;
import org.junit.jupiter.api.Test;

final class DisabledConsoleTest {
  @Test
  @Disabled("registered, but skipped at runtime")
  void isSkipped() {
    throw new AssertionError("a disabled test ran");
  }
}
