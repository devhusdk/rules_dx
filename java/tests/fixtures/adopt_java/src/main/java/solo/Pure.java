// Foreign Java stdlib-only unit: adopted without upstream changes.
package solo;

/** The Pure fixture. */
public final class Pure {
  private Pure() {}

  /** The pure method. */
  public static String pure(final String name) {
    return "hello " + name;
  }
}
