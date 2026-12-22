package manifest_class_path;

/** A class in a jar whose manifest names a jar that does not exist. */
public final class Answer {
  private Answer() {}

  /** Returns the answer. */
  public static int get() {
    return 42;
  }
}
