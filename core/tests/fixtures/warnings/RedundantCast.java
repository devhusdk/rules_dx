package warnings;

final class RedundantCast {
  private RedundantCast() {}

  static String same(final String text) {
    return (String) text;
  }
}
