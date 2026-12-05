package org.example.adoptandroid;

/** Checks the adopt report. */
public final class ReportTest {
  private ReportTest() {}

  /** Runs the check. */
  public static void main(final String[] args) {
    final String got = Report.format("words=2", "Adopt Android", "hello world", "jni");
    final String want = "native=words=2\nresource=Adopt Android\nasset=hello world\nbridge=jni";
    if (!got.equals(want)) {
      throw new AssertionError("got '" + got + "', want '" + want + "'");
    }
  }
}
