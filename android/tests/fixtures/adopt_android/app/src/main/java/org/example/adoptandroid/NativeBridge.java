package org.example.adoptandroid;

/** Calls into the native library of the app. */
public final class NativeBridge {
  private NativeBridge() {}

  static {
    System.loadLibrary("adopt_apk_bin");
  }

  /**
   * Summarizes the report text in native code.
   *
   * @param text the report
   * @return the summary
   */
  public static native String summarize(String text);
}
