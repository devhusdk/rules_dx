// Java binary whose main_class comes from the target name.
package hello;

/** The InferredMain fixture. */
public final class InferredMain {
  private InferredMain() {}

  /** Runs the program. */
  public static void main(String[] args) {
    System.out.println(Hello.hello("world"));
  }
}
