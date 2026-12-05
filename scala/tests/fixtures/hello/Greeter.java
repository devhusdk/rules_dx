// Java class compiled alongside the mixed_lib sources.
package hello;

/** Greets. */
public final class Greeter {
  private Greeter() {}

  /** Returns a greeting. */
  public static String greet(final String name) {
    return "hi " + name;
  }
}
