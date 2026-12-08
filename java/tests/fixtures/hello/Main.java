// Seed Java binary; consumer of java_binary.
package hello;

import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;

/** The Main fixture. */
public final class Main {
  private Main() {}

  /** Runs the program. */
  public static void main(String[] args) {
    try (PrintStream out =
        new PrintStream(
            new FileOutputStream(FileDescriptor.out),
            /* autoFlush= */ true,
            StandardCharsets.UTF_8)) {
      out.println(Hello.hello("world"));
    }
  }
}
