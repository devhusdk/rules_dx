package conformance;

/** The Greet fixture. */
public final class Greet {
  private Greet() {}

  /** The greet method. */
  public static String greet(final String name) {
    return "hello " + name;
  }
}
