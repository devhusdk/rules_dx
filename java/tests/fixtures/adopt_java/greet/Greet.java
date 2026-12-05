// Foreign Java greeting implementation: adopted without upstream changes.
package greet;

import java.util.Objects;

/** The Greet fixture. */
public final class Greet {
  private Greet() {}

  /** The greet method. */
  public static String greet(final String name) {
    return "hello " + Objects.requireNonNull(name);
  }
}
