package consumer;

public final class Greet {
  private Greet() {}

  public static String greet(final String name) {
    return "hello " + name;
  }
}
