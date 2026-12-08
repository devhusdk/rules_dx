// Java binary whose main_class comes from the target name.
package hello;

import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;

/** The InferredMain fixture. */
public final class InferredMain {
  private InferredMain() {}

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
