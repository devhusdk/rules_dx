package checks;

/** Greets by name. */
public final class Greet {
  private Greet() {}

  /** Returns a greeting. */
  public static String greet(final String name) {
    return "hello " + name;
  }
}
