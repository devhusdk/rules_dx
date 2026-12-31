package ignored_result;

import java.util.Locale;

public final class IgnoredResult {
  private IgnoredResult() {}

  public static void shout(String text) {
    text.toUpperCase(Locale.ROOT);
  }
}
