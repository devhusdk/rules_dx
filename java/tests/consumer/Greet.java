package consumer;

/** The consumer Greet fixture. */
public final class Greet {
  private Greet() {}

  /** Greets a name. */
  public static String greet(final String name) {
    return "hello " + name;
  }
}
