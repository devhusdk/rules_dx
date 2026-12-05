package tests.fixtures.fuzz;

/** The ParseFuzz fixture. */
public final class ParseFuzz {
  private ParseFuzz() {}

  /** The fuzzer test one input method. */
  public static void fuzzerTestOneInput(final byte[] data) {
    if (data.length >= 3 && data[0] == 'f' && data[1] == 'u' && data[2] == 'z') {
      throw new IllegalStateException("planted crash");
    }
  }
}
