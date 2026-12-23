package manifest_class_path;

/** Compiles against the jar that holds {@link Answer}. */
public final class Caller {
  private Caller() {}

  /** Returns twice the answer. */
  public static int twice() {
    return 2 * Answer.get();
  }
}
