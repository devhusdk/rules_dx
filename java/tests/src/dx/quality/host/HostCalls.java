package dx.quality.host;

/** What the tests of the tool host share. */
final class HostCalls {
  private HostCalls() {}

  /** The exit code and output of a run. */
  record Ran(int code, String stdout, String stderr) {}

  /** Returns {@code text} as a JSON string. */
  static String quoted(final String text) {
    return "\"" + text.replace("\\", "\\\\") + "\"";
  }
}
