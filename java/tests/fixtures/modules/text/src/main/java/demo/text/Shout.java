package demo.text;

/** Makes a text loud. */
public final class Shout {
  private Shout() {}

  /** Returns the text with an exclamation mark. */
  public static String of(final String text) {
    return text + Marks.END;
  }
}
