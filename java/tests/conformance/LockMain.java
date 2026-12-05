package conformance;

import org.junit.Assert;

/** The LockMain fixture. */
public final class LockMain {
  private LockMain() {}

  /** Runs the program. */
  public static void main(String[] args) {
    final String greeting = "hello lock";
    Assert.assertTrue(greeting.startsWith("hello"));
    System.out.println(greeting);
  }
}
