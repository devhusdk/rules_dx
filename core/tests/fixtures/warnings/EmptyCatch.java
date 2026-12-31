package core.tests.fixtures.warnings;

final class EmptyCatch {
  private EmptyCatch() {}

  static int parse(final String text) {
    int value = 0;
    try {
      value = Integer.parseInt(text);
    } catch (final NumberFormatException e) {
    }
    return value;
  }
}
