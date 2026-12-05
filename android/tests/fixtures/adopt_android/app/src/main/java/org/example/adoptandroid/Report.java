package org.example.adoptandroid;

/** Formats the adopt report. */
public final class Report {
  private Report() {}

  /** Joins the report lines. */
  public static String format(
      final String nativeSummary,
      final String resource,
      final String asset,
      final String bridge) {
    return "native="
        + nativeSummary
        + "\n"
        + "resource="
        + resource
        + "\n"
        + "asset="
        + asset
        + "\n"
        + "bridge="
        + bridge;
  }
}
