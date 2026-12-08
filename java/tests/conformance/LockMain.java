package conformance;

import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import org.junit.Assert;

/** The LockMain fixture. */
public final class LockMain {
  private LockMain() {}

  /** Runs the program. */
  public static void main(final String[] args) {
    final String greeting = "hello lock";
    Assert.assertTrue(greeting.startsWith("hello"));
    try (PrintStream out =
        new PrintStream(
            new FileOutputStream(FileDescriptor.out),
            /* autoFlush= */ true,
            StandardCharsets.UTF_8)) {
      out.println(greeting);
    }
  }
}
