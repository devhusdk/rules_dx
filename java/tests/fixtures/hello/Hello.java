// Seed Java library; consumer of java_library.
package hello;

/** The Hello fixture. */
public final class Hello {
  private Hello() {}

  /** The hello method. */
  public static String hello(final String name) {
    return "hello " + name;
  }
}
