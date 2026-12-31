package core.tests.fixtures.warnings;

final class IgnoredResult {
  private IgnoredResult() {}

  static String shout(final String text) {
    text.toUpperCase(java.util.Locale.ROOT);
    return text;
  }
}
