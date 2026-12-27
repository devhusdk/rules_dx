package stdlib;

import scala.Option;

/** Uses the Maven scala-library from Java. */
public final class Carrier {
  private Carrier() {}

  /** Returns a name read through a Scala type. */
  public static String name() {
    return Option.apply("carrier").get();
  }
}
