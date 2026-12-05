// Seed Java binary; consumer of java_binary.
package hello;

/** The Main fixture. */
public final class Main {
  private Main() {}

  /** Runs the program. */
  public static void main(String[] args) {
    System.out.println(Hello.hello("world"));
  }
}
