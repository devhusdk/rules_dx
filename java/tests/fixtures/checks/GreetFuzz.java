package checks;

import java.nio.charset.StandardCharsets;

/** Fuzzes the greeting. */
public final class GreetFuzz {
  private GreetFuzz() {}

  /** Checks one input. */
  public static void fuzzerTestOneInput(final byte[] data) {
    final String name = new String(data, StandardCharsets.UTF_8);
    if (!Greet.greet(name).endsWith(name)) {
      throw new IllegalStateException("the greeting lost the name");
    }
  }
}
