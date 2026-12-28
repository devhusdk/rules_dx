package quality.testdata.jvm_owned;

final class JavaIgnored {
  private JavaIgnored() {}

  // the plugin needs it
  @SuppressWarnings("StringCaseLocaleUsage")
  static String above(String name) {
    return name.toUpperCase();
  }

  @SuppressWarnings("StringCaseLocaleUsage") // the plugin needs it
  static String beside(String name) {
    return name.toUpperCase();
  }

  static byte[] reported(String name) {
    return name.getBytes();
  }
}
