package genbinary;

/** The library half of the fixture. */
public final class Greet {
  private Greet() {}

  /** Greets a name. */
  public static String greet(final String name) {
    return "hello " + name;
  }
}
