package org.example.adoptandroid;

import java.util.Objects;

/** Checks the adopt report. */
public final class ReportCheck {
  private ReportCheck() {}

  /** Runs the check. */
  public static void main(final String[] args) {
    final String got = Report.format("words=2", "Adopt Android", "hello world", "jni");
    final String want = "native=words=2\nresource=Adopt Android\nasset=hello world\nbridge=jni";
    if (!Objects.equals(got, want)) {
      throw new AssertionError("got '" + got + "', want '" + want + "'");
    }
  }
}
