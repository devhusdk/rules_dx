// Java class compiled alongside the mixed_lib sources.
package hello;

/** Greets people by name. */
public final class Greeter {
  private Greeter() {}

  /** Returns a greeting for {@code name}. */
  public static String greet(String name) {
    return "hi " + name;
  }
}
